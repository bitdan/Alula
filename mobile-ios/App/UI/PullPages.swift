import AlulaConnection
import AlulaProtocol
import AlulaSync
import SwiftUI

// Opening a pull request, and what others say about it. Their words are never read as Markdown.

/// What happened to the last try. `needsLook`: only a new look helps.
private struct Problem {
    let words: String
    let needsLook: Bool
    var pull: PullRequest?
}

/// From what would be pushed, over what to write, to the question before it leaves the computer.
struct OpenPullView: View {
    private struct Look: Equatable {
        let isOnline: Bool
        let count: Int
    }

    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    @State private var pages: [ProgressPage] = []
    @State private var looks = 0
    @State private var ready: PullReady?
    @State private var problem: Problem?
    @State private var isWriting = false
    @State private var isCreating = false
    @State private var isAsking = false
    @State private var written: PullWords?
    @State private var title = ""
    @State private var words = ""
    @State private var base = ""
    @State private var isDraft = false
    @Environment(\.dismiss) private var dismiss

    private var isOnline: Bool { computer.observed.status == .online }

    var body: some View {
        NavigationStack(path: $pages) {
            Form { content }
                .scrollContentBackground(.hidden)
                .background(Color.appGrouped)
                .navigationTitle("open_pull")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar { ToolbarItem(placement: .confirmationAction) { Button("close") { dismiss() }.disabled(isCreating) } }
                .navigationDestination(for: ProgressPage.self) { page in
                    // It is open now, so there is no way back to what was filled in.
                    ProgressPageView(queue: queue, computer: computer, sessionKey: sessionKey, page: page, onOpenPull: nil) { dismiss() }
                        .navigationBarBackButtonHidden(pages.count == 1)
                }
        }
        .interactiveDismissDisabled(isCreating)
        .alert(text(isDraft ? "pull_confirm_draft" : "pull_confirm"), isPresented: $isAsking, presenting: ready) { seen in
            Button("pull_push_and_open") { create(seen) }
            Button("cancel", role: .cancel) {}
        } message: { seen in
            Text(verbatim: explain(seen))
        }
        .task(id: Look(isOnline: isOnline, count: looks)) { await look() }
    }

    @ViewBuilder private var content: some View {
        if let ready {
            about(ready)
            Section("pull_title") { TextField("pull_title", text: $title, axis: .vertical).lineLimit(1...4) }.disabled(isCreating)
            Section("pull_body") { TextField("pull_body", text: $words, axis: .vertical).lineLimit(5...14) }.disabled(isCreating)
            Section {
                if isWriting {
                    Progressing(key: "pull_writing")
                } else {
                    Button("pull_write") { write(ready) }.disabled(isCreating || !isOnline)
                }
                if let written {
                    Text("pull_written").font(.footnote).foregroundStyle(Color.appMuted)
                    Text(verbatim: written.title).fontWeight(.semibold)
                    Text(verbatim: written.body).font(.subheadline)
                    Button("pull_use_written") { use(written) }.disabled(isCreating)
                }
            }
            Section("pull_base") {
                TextField("pull_base", text: $base).textInputAutocapitalization(.never).autocorrectionDisabled()
                Toggle("pull_as_draft", isOn: $isDraft)
            }
            .disabled(isCreating)
        } else if problem == nil {
            Progressing(key: isOnline ? "pull_looking" : "error_offline")
        }
        if let problem {
            Section {
                Failure(words: problem.words)
                if let pull = problem.pull {
                    Button("pull_show") { pages = [.pull(pull.url)] }
                } else if ready == nil || problem.needsLook {
                    Button("look_again", action: lookAgain).disabled(!isOnline)
                }
            }
        }
        if ready != nil && problem?.needsLook != true && problem?.pull == nil {
            Section {
                if isCreating {
                    Progressing(key: "pull_creating")
                } else {
                    Button("pull_next") { isAsking = true }
                        .fontWeight(.semibold)
                        .disabled(!isOnline || isWriting || trimmed(title).isEmpty || trimmed(base).isEmpty)
                }
            }
        }
    }

    /// What leaves the computer, where to, and what stays behind.
    private func about(_ seen: PullReady) -> some View {
        Section {
            Text(verbatim: text("pull_pushes", seen.branch, seen.remote, seen.repo))
            if seen.dirty > 0 { Text(verbatim: text("pull_dirty", seen.dirty)).font(.footnote).foregroundStyle(Color.appWarning) }
            if !seen.commits.isEmpty {
                let total = seen.total ?? Int64(seen.commits.count)
                DisclosureGroup {
                    ForEach(seen.commits.indices, id: \.self) { Text(verbatim: seen.commits[$0]).font(.subheadline) }
                    if total > Int64(seen.commits.count) { Text("more_progress").font(.footnote).foregroundStyle(Color.appMuted) }
                } label: {
                    Text(verbatim: text("pull_commits", total))
                }
            }
        }
    }

    private func explain(_ seen: PullReady) -> String {
        [
            trimmed(title),
            text("pull_pushes", seen.branch, seen.remote, seen.repo),
            text("pull_goes_to", trimmed(base)),
            seen.total.map { text("pull_commits", $0) } ?? "",
            seen.dirty > 0 ? text("pull_dirty", seen.dirty) : "",
            text("pull_seen_by_others"),
        ].filter { !$0.isEmpty }.joined(separator: "\n\n")
    }

    private func trimmed(_ text: String) -> String {
        text.trimmingCharacters(in: .whitespacesAndNewlines)
    }

    private func use(_ found: PullWords) {
        title = found.title
        words = found.body
        written = nil
    }

    private func lookAgain() {
        ready = nil
        problem = nil
        looks += 1
    }

    private func explainFailure(_ result: ActionResult) -> Problem {
        guard case .stopped(let stop) = result else {
            let words = result == .lost && isCreating ? text("pull_lost") : fullReason(of: result)
            return Problem(words: words, needsLook: result == .lost)
        }
        let isUntouched = isCreating && ![.push, .create, .exists, .other].contains(stop.why)
        let words = [isUntouched ? text("pull_nothing_pushed") : "", fullReason(of: result)].filter { !$0.isEmpty }
        return Problem(words: words.joined(separator: "\n\n"), needsLook: stop.why == .changed, pull: stop.pull)
    }

    private func look() async {
        // What was filled in must not go away under the user's fingers only because the connection was.
        if !isOnline || ready != nil { return }
        problem = nil
        let answer: Answer<PullReady> = await queue.ask { [computer, sessionKey] in computer.preparePull(sessionKey, onResult: $0) }
        if Task.isCancelled { return }
        switch answer {
        case .got(let found):
            ready = found
            if title.isEmpty { title = found.title }
            if words.isEmpty { words = found.body }
            if base.isEmpty { base = found.base }
        case .failed(let result): problem = explainFailure(result)
        }
    }

    private func write(_ seen: PullReady) {
        isWriting = true
        written = nil
        problem = nil
        let before = [title, words]
        Task {
            let answer: Answer<PullWords> = await queue.ask { [computer, sessionKey] in
                computer.writePull(sessionKey, mark: seen.mark, onResult: $0)
            }
            switch answer {
            case .got(let found): if before == [title, words] { use(found) } else { written = found }
            case .failed(let result): problem = explainFailure(result)
            }
            isWriting = false
        }
    }

    private func create(_ seen: PullReady) {
        isCreating = true
        problem = nil
        let order = PullOrder(mark: seen.mark, title: trimmed(title), body: words, base: trimmed(base), isDraft: isDraft)
        Task {
            let answer: Answer<PullRequest> = await queue.ask { [computer, sessionKey] in computer.createPull(sessionKey, order, onResult: $0) }
            switch answer {
            case .got(let pull): pages = [.pull(pull.url)]
            case .failed(let result): problem = explainFailure(result)
            }
            isCreating = false
        }
    }
}

/// Something takes its time.
struct Progressing: View {
    let key: String

    var body: some View {
        HStack(spacing: 8) {
            ProgressView()
            Text(verbatim: text(key)).font(.subheadline).foregroundStyle(Color.appMuted)
        }
    }
}

struct Failure: View {
    let words: String

    var body: some View {
        Text(verbatim: words).font(.subheadline).foregroundStyle(Color.appDanger).textSelection(.enabled)
    }
}

/// The checks and opinions of one pull request. Asked for again only while somebody looks at them, and no sooner than the computer says.
struct PullPage: View {
    private struct Question: Equatable {
        let isOnline: Bool
        let isActive: Bool
        let tries: Int
    }

    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let url: String
    @State private var detail: PullDetail?
    @State private var failure: String?
    @State private var tries = 0
    @State private var leavingFor: String?
    @State private var notice: Notice?
    @Environment(\.scenePhase) private var phase
    @Environment(\.openURL) private var openURL

    var body: some View {
        let isOnline = computer.observed.status == .online
        let isLeaving = Binding { leavingFor != nil } set: { if !$0 { leavingFor = nil } }
        let site = leavingFor.flatMap(siteOf)
        List {
            if detail == nil || failure != nil { waiting(isOnline: isOnline).listRowBackground(Color.clear) }
            if let detail { known(detail, isOnline: isOnline) } else { browser(url).listRowBackground(Color.clear) }
        }
        .listStyle(.plain)
        .scrollContentBackground(.hidden)
        .alert(site.map { text("leads_to", $0) } ?? text("not_a_page"), isPresented: isLeaving, presenting: leavingFor) { address in
            if site != nil { Button("open_in_browser") { open(address) } }
            Button("cancel", role: .cancel) {}
        } message: { address in
            Text(verbatim: address)
        }
        .notice($notice)
        .task(id: Question(isOnline: isOnline, isActive: phase == .active, tries: tries)) { await follow() }
    }

    private func waiting(isOnline: Bool) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            if let failure { Failure(words: failure) } else { Progressing(key: "checks_loading") }
            if failure != nil && isOnline { Button("retry") { tries += 1 }.buttonStyle(SideButtonStyle()) }
        }
    }

    private func browser(_ address: String) -> some View {
        Button("open_in_browser") {
            if isPullPage(address) { open(address) } else { notice = Notice(id: "pull_not_a_page") }
        }
        .buttonStyle(.borderless)
        .font(.footnote)
    }

    @ViewBuilder private func known(_ detail: PullDetail, isOnline: Bool) -> some View {
        let mayAct = computer.observed.access != .read
        Section {
            VStack(alignment: .leading, spacing: 6) {
                PullAbout(pull: detail.pull)
                browser(detail.pull.url)
            }
        }
        .listRowBackground(Color.clear)
        Section("checks") {
            if detail.checks.isEmpty { Text("no_checks").font(.footnote).foregroundStyle(Color.appMuted) }
            if detail.hasFailed && mayAct { NavigationLink("hand_checks", value: ProgressPage.handOver(detail.mark, .checks)).disabled(!isOnline) }
            ForEach(detail.checks.indices, id: \.self) { index in
                CheckRow(check: detail.checks[index]) { leavingFor = $0 }
            }
            if detail.moreChecks > 0 { Text(verbatim: text("more_checks", detail.moreChecks)).font(.footnote).foregroundStyle(Color.appMuted) }
        }
        .listRowBackground(Color.clear)
        Section("reviews") {
            if detail.reviews.isEmpty { Text("no_reviews").font(.footnote).foregroundStyle(Color.appMuted) }
            if detail.hasWishes && mayAct { NavigationLink("hand_reviews", value: ProgressPage.handOver(detail.mark, .reviews)).disabled(!isOnline) }
            ForEach(detail.reviews.indices, id: \.self) { ReviewRow(review: detail.reviews[$0]) }
            if detail.moreReviews > 0 { Text(verbatim: text("more_reviews", detail.moreReviews)).font(.footnote).foregroundStyle(Color.appMuted) }
        }
        .listRowBackground(Color.clear)
    }

    private func open(_ address: String) {
        guard let url = URL(string: address) else { return notice = Notice(id: "pull_not_a_page") }
        openURL(url) { isOpened in
            if !isOpened { notice = Notice(id: "no_browser") }
        }
    }

    private func follow() async {
        if phase != .active { return }
        while !Task.isCancelled {
            let answer: Answer<PullDetail> = await queue.ask { [computer, sessionKey, url] in computer.getPullDetail(sessionKey, url: url, onResult: $0) }
            if Task.isCancelled { return }
            switch answer {
            case .got(let found):
                detail = found
                failure = nil
                guard let again = found.again else { return }
                try? await Task.sleep(for: .milliseconds(again))
            case .failed(let result):
                failure = fullReason(of: result)
                return
            }
        }
    }
}

private struct CheckRow: View {
    let check: Check
    let onOpen: (String) -> Void

    var body: some View {
        if let url = check.url {
            Button { onOpen(url) } label: { words }
        } else {
            words
        }
    }

    private var words: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(verbatim: check.name).foregroundStyle(Color.appText)
            Text(verbatim: text("check_\(check.state.rawValue)")).font(.footnote).foregroundStyle(stateColor)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(.rect)
        .accessibilityElement(children: .combine)
    }

    private var stateColor: Color {
        switch check.state {
        case .failed: .appDanger
        case .running: .appAccent
        case .passed: .appOk
        case .cancelled, .skipped: .appMuted
        }
    }
}

private struct ReviewRow: View {
    let review: Review

    var body: some View {
        let who = [review.author, review.role == "NONE" ? "" : review.role].filter { !$0.isEmpty }.joined(separator: " · ")
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 8) {
                Text(verbatim: who).foregroundStyle(Color.appText)
                if let verdict = review.verdict { Text(verbatim: text("opinion_\(verdict.rawValue)")).foregroundStyle(color(of: verdict)) }
            }
            .font(.footnote)
            if let place = review.place { small(review.isOutdated ? "\(place) · \(text("review_outdated"))" : place) }
            if !review.text.isEmpty { Text(verbatim: review.text).font(.subheadline).foregroundStyle(Color.appText).textSelection(.enabled) }
            if review.isCut { small(text("review_cut")) }
            if !review.asks && !review.text.isEmpty { small(text("review_not_handed")) }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    private func small(_ words: String) -> some View {
        Text(verbatim: words).font(.footnote).foregroundStyle(Color.appMuted)
    }

    private func color(of verdict: Opinion) -> Color {
        switch verdict {
        case .approved: .appOk
        case .changes: .appDanger
        case .comment: .appMuted
        }
    }
}

/// The whole message first, then the button that sends it.
struct HandOverPage: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let mark: String
    let what: HandOverKind
    @State private var isSending = false
    @State private var isSent = false
    @State private var failure: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        Asked(queue: queue, computer: computer, reason: mark, whenMissing: "missing", loading: "hand_preparing") { [computer, sessionKey, mark, what] in
            computer.prepareHandOver(sessionKey, mark: mark, what, onResult: $0)
        } content: { (known: HandOver) in
            let chunks = splitIntoChunks(known.text)
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    ForEach(chunks.indices, id: \.self) { Text(verbatim: chunks[$0]).font(.footnote.monospaced()).textSelection(.enabled) }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(16)
            }
            .safeAreaInset(edge: .bottom, spacing: 0) { bottom(known).background(Color.appBackground) }
        }
    }

    private func bottom(_ known: HandOver) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            if let failure { Failure(words: failure) }
            if isSent {
                Text("hand_sent").font(.subheadline)
                Button("back") { dismiss() }.buttonStyle(SideButtonStyle())
            } else if isSending {
                Progressing(key: "message_sending")
            } else {
                if failure == nil { Text("hand_hint").font(.footnote).foregroundStyle(Color.appMuted) }
                Button("hand_send") { send(known) }.buttonStyle(MainButtonStyle()).disabled(computer.observed.status != .online)
            }
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .overlay(alignment: .top) { Divider() }
    }

    private func send(_ known: HandOver) {
        isSending = true
        failure = nil
        Task {
            let result: ActionResult = await queue.ask { [computer, sessionKey] in computer.sendHandOver(sessionKey, known.hand, onResult: $0) }
            isSending = false
            if result == .done { isSent = true } else { failure = fullReason(of: result, whenMissing: "hand_gone") }
        }
    }
}
