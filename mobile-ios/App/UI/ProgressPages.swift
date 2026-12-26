import AlulaConnection
import AlulaProtocol
import AlulaSync
import SwiftUI

// How far a session is: its plan, subagents and background tasks, and the pull requests it opened.

enum ProgressPage: Hashable, Identifiable {
    case plan
    case agents
    case tasks
    case task(String)
    case pulls
    /// One pull request, by its address.
    case pull(String)
    /// What would go to the agent, from the checks with this mark.
    case handOver(String, HandOverKind)

    var id: Self { self }

    var title: String {
        switch self {
        case .plan: "plan"
        case .agents: "subagents"
        case .tasks: "background_tasks"
        case .task: "background_task"
        case .pulls: "pull_requests"
        case .pull: "pull_request"
        case .handOver(_, let what): what == .checks ? "hand_checks" : "hand_reviews"
        }
    }
}

private let askedAgainAfter = Duration.seconds(2)

/// One line above the text box that says what there is. Takes no room when there is nothing.
struct ProgressStrip: View {
    let progress: SessionProgress?
    let pulls: PullSummary?
    let onOpen: (ProgressPage) -> Void

    var body: some View {
        let counts = countProgress(progress)
        if !counts.isEmpty || pulls != nil {
            ScrollView(.horizontal) {
                HStack(spacing: 8) {
                    if let plan = counts.plan { Chip(words: text("strip_plan", plan.part, plan.all), onTap: { onOpen(.plan) }) { EmptyView() } }
                    if let agents = counts.agents { running(agents, "strip_agents", .agents) }
                    if let tasks = counts.tasks { running(tasks, "strip_tasks", .tasks) }
                    if let pulls { Chip(words: text("strip_pulls", pulls.count), onTap: { onOpen(.pulls) }) { PullSign(state: pulls.state) } }
                }
                .padding(.horizontal, 12)
            }
            .scrollIndicators(.hidden)
        }
    }

    private func running(_ count: PartOf, _ key: String, _ page: ProgressPage) -> some View {
        let isRunning = count.part > 0
        return Chip(words: isRunning ? text(key + "_running", count.part) : text(key, count.all), onTap: { onOpen(page) }) {
            if isRunning { Circle().fill(Color.appAccent).frame(width: 7, height: 7) }
        }
    }
}

private struct Chip<Sign: View>: View {
    let words: String
    let onTap: () -> Void
    @ViewBuilder let sign: () -> Sign

    var body: some View {
        Button(action: onTap) {
            HStack(spacing: 6) {
                sign()
                Text(verbatim: words).font(.footnote).foregroundStyle(Color.appText).lineLimit(1)
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 5)
            .frame(minHeight: 32)
            .background(Color.appSurface, in: .capsule)
            .overlay(Capsule().strokeBorder(Color.appBorder))
            // Taller to the finger than to the eye.
            .frame(minHeight: 44)
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
    }
}

private struct PullSign: View {
    let state: PullState?

    var body: some View {
        Image(systemName: "arrow.triangle.pull").font(.caption.weight(.semibold)).foregroundStyle(color(of: state)).accessibilityHidden(true)
    }
}

/// In a row of the list: the sign and how many.
struct PullBadge: View {
    let pulls: PullSummary
    let onOpen: () -> Void

    var body: some View {
        Button(action: onOpen) {
            HStack(spacing: 3) {
                PullSign(state: pulls.state)
                Text(verbatim: String(pulls.count)).font(.footnote.weight(.semibold)).foregroundStyle(color(of: pulls.state))
            }
            // Larger than it looks, so that a finger does not open the session instead.
            .padding(.leading, 16)
            .padding(.vertical, 12)
            .contentShape(.rect)
        }
        .buttonStyle(.borderless)
        .padding(.vertical, -12)
        .accessibilityLabel(Text(verbatim: "\(text("strip_pulls", pulls.count)), \(describe(pulls.state))"))
    }
}

private func color(of state: PullState?) -> Color {
    switch state {
    case .open: .appOk
    case .merged: .appMerged
    case .closed: .appDanger
    case .draft, nil: .appMuted
    }
}

private func color(of state: TaskState) -> Color {
    switch state {
    case .running: .appAccent
    case .done: .appOk
    case .failed: .appDanger
    case .stopped, .interrupted, .unknown: .appMuted
    }
}

/// Above everything else, beginning with `first`.
struct ProgressPages: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let first: ProgressPage
    /// Leads to a new pull request, and closes this first.
    let onOpenPull: () -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            view(of: first).navigationDestination(for: ProgressPage.self) { view(of: $0) }
        }
    }

    private func view(of page: ProgressPage) -> some View {
        ProgressPageView(queue: queue, computer: computer, sessionKey: sessionKey, page: page, onOpenPull: onOpenPull) { dismiss() }
    }
}

/// One of the pages, with its title.
struct ProgressPageView: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let page: ProgressPage
    let onOpenPull: (() -> Void)?
    let onClose: () -> Void

    var body: some View {
        content
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .background(Color.appBackground)
            .navigationTitle(text(page.title))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("close", action: onClose) } }
    }

    @ViewBuilder private var content: some View {
        let progress = computer.observed.conversations[sessionKey]?.progress
        switch page {
        case .plan:
            Listed(items: progress?.plan ?? [], hasMore: progress?.more == true) { step, _ in StepRow(step: step) }
        case .agents:
            Listed(items: progress?.agents ?? [], hasMore: progress?.more == true) { agent, now in AgentRow(agent: agent, now: now) }
        case .tasks:
            Listed(items: progress?.tasks ?? [], hasMore: progress?.more == true) { task, now in
                NavigationLink(value: ProgressPage.task(task.id)) {
                    VStack(alignment: .leading, spacing: 3) {
                        Text(verbatim: task.title).foregroundStyle(Color.appText)
                        TaskStatus(task: task, now: now)
                    }
                }
            }
        case .task(let id):
            TaskPage(queue: queue, computer: computer, sessionKey: sessionKey, id: id, task: progress?.tasks.first { $0.id == id })
        case .pulls:
            PullsPage(queue: queue, computer: computer, sessionKey: sessionKey, onOpenPull: onOpenPull)
        case .pull(let url):
            PullPage(queue: queue, computer: computer, sessionKey: sessionKey, url: url)
        case .handOver(let mark, let what):
            HandOverPage(queue: queue, computer: computer, sessionKey: sessionKey, mark: mark, what: what)
        }
    }
}

private struct Listed<Item, Row: View>: View {
    let items: [Item]
    let hasMore: Bool
    @ViewBuilder let row: (Item, Int64) -> Row

    var body: some View {
        if items.isEmpty {
            Text("nothing_there").font(.subheadline).foregroundStyle(Color.appMuted).padding(16)
        } else {
            TimelineView(.periodic(from: .now, by: 1)) { time in
                List {
                    ForEach(items.indices, id: \.self) { row(items[$0], milliseconds(time.date)).listRowBackground(Color.clear) }
                    if hasMore { Text("more_progress").font(.footnote).foregroundStyle(Color.appMuted).listRowBackground(Color.clear) }
                }
                .listStyle(.plain)
                .scrollContentBackground(.hidden)
            }
        }
    }
}

private func milliseconds(_ date: Date) -> Int64 {
    Int64(date.timeIntervalSince1970 * 1000)
}

private struct StepRow: View {
    let step: PlanStep

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(verbatim: step.text)
                .fontWeight(step.state == .active ? .semibold : .regular)
                .foregroundStyle(step.state == .pending ? Color.appMuted : .appText)
            Text(verbatim: text("step_\(step.state.rawValue)")).font(.footnote).foregroundStyle(stateColor)
        }
        .accessibilityElement(children: .combine)
    }

    private var stateColor: Color {
        switch step.state {
        case .done: .appOk
        case .active: .appAccent
        case .pending: .appMuted
        }
    }
}

private struct AgentRow: View {
    let agent: Subagent
    let now: Int64

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            Text(verbatim: agent.title).foregroundStyle(Color.appText)
            Text(verbatim: "\(text("task_\(agent.state.rawValue)")) · \(describeElapsed(secondsOf(since: agent.since, took: agent.took, now: now)))")
                .font(.footnote)
                .foregroundStyle(color(of: agent.state))
        }
        .accessibilityElement(children: .combine)
    }
}

private struct TaskStatus: View {
    let task: AlulaProtocol.BackgroundTask
    let now: Int64

    var body: some View {
        let state = text(task.isStopping && task.state == .running ? "task_stopping" : "task_\(task.state.rawValue)")
        let exit = task.state == .failed ? task.exit.map { text("exit_code", $0) } : nil
        let parts = [state, exit, describeElapsed(secondsOf(since: task.since, took: task.took, now: now))].compactMap { $0 }
        VStack(alignment: .leading, spacing: 3) {
            Text(verbatim: parts.joined(separator: " · ")).foregroundStyle(color(of: task.state))
            if let problem = task.state == .running ? task.stopError : task.error, !problem.isEmpty {
                Text(verbatim: problem).foregroundStyle(Color.appDanger)
            }
        }
        .font(.footnote)
    }
}

/// `task` is nil once the computer does not list it any more.
private struct TaskPage: View {
    private struct Question: Equatable {
        let isOnline: Bool
        let isRunning: Bool
        let isActive: Bool
        let tries: Int
    }

    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let id: String
    let task: AlulaProtocol.BackgroundTask?
    @State private var output: TaskOutput?
    @State private var lines: [TextLine] = []
    @State private var failure: String?
    @State private var tries = 0
    @State private var notice: Notice?
    @Environment(\.scenePhase) private var phase

    private var isRunning: Bool { task?.state == .running }

    var body: some View {
        let isOnline = computer.observed.status == .online
        let end = "end"
        ScrollViewReader { reader in
            ScrollView {
                LazyVStack(alignment: .leading, spacing: 0) {
                    about(isOnline: isOnline)
                    Divider()
                    if output == nil || failure != nil { waiting(isOnline: isOnline) }
                    if let output { written(output) }
                    Color.clear.frame(height: 24).id(end)
                }
            }
            .overlay(alignment: .bottomTrailing) {
                if lines.count > 20 {
                    Button("latest", systemImage: "arrow.down") { reader.scrollTo(end, anchor: .bottom) }.buttonStyle(RoundButtonStyle()).padding(12)
                }
            }
        }
        .notice($notice)
        .task(id: Question(isOnline: isOnline, isRunning: isRunning, isActive: phase == .active, tries: tries)) { await follow() }
    }

    private func about(isOnline: Bool) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            if let task {
                Text(verbatim: task.title).font(.headline).foregroundStyle(Color.appText)
                TimelineView(.periodic(from: .now, by: 1)) { TaskStatus(task: task, now: milliseconds($0.date)) }
                if isRunning && computer.observed.access != .read {
                    Button(task.isStopping ? "task_stopping" : "stop", action: stop)
                        .buttonStyle(SideButtonStyle())
                        .disabled(!isOnline || task.isStopping)
                    Text("stop_task_hint").font(.footnote).foregroundStyle(Color.appMuted)
                }
            } else {
                Text("task_missing").font(.subheadline).foregroundStyle(Color.appMuted)
            }
        }
        .padding(16)
    }

    private func waiting(isOnline: Bool) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(text(failure ?? "loading_short")).font(.subheadline).foregroundStyle(Color.appMuted)
            if failure != nil && isOnline { Button("retry") { tries += 1 }.buttonStyle(SideButtonStyle()) }
        }
        .padding(16)
    }

    @ViewBuilder private func written(_ output: TaskOutput) -> some View {
        if let command = output.command, !command.isEmpty {
            VStack(alignment: .leading, spacing: 4) {
                CodeView(text: command, title: text("command"))
                if output.isCommandCut { warning("command_cut") }
            }
            .padding([.horizontal, .top], 16)
        }
        VStack(alignment: .leading, spacing: 4) {
            Text("output").foregroundStyle(Color.appMuted)
            if output.isUnreadable {
                warning("output_unreadable")
            } else if output.output.isEmpty {
                Text(isRunning ? "no_output_yet" : "no_output").foregroundStyle(Color.appMuted)
            } else if output.isCut {
                warning("output_cut")
            }
        }
        .font(.footnote)
        .padding(.horizontal, 16)
        .padding(.top, 12)
        .padding(.bottom, 6)
        ForEach(lines.indices, id: \.self) { index in
            Text(verbatim: lines[index].text.isEmpty ? " " : lines[index].text)
                .font(.footnote.monospaced())
                .textSelection(.enabled)
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 16)
        }
    }

    private func warning(_ key: LocalizedStringKey) -> some View {
        Text(key).font(.footnote).foregroundStyle(Color.appWarning)
    }

    private func stop() {
        Task {
            let result: ActionResult = await queue.ask { [computer, sessionKey, id] in computer.stopTask(sessionKey, id, onResult: $0) }
            notice = describe(result)
        }
    }

    /// Asks again and again while it runs and is looked at, and once more after it ended.
    private func follow() async {
        if phase != .active { return }
        repeat {
            let known = output
            let answer: Answer<TaskOutput> = await queue.ask { [computer, sessionKey, id] in
                computer.getTaskOutput(sessionKey, id, known: known, onResult: $0)
            }
            if Task.isCancelled { return }
            switch answer {
            case .got(let found):
                if found != output {
                    output = found
                    lines = textLines(found.output)
                }
                failure = nil
            case .failed(let result):
                failure = result == .refused(.notFound) ? "task_missing" : describe(result)?.id
                return
            }
            try? await Task.sleep(for: askedAgainAfter)
        } while isRunning && !Task.isCancelled
    }
}

/// Also for the list of sessions, where only the pull requests can be looked at.
private struct PullsPage: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let onOpenPull: (() -> Void)?
    @State private var notice: Notice?
    @Environment(\.openURL) private var openURL

    var body: some View {
        // The computer does not say when one changes, but the summary does.
        let session = computer.observed.sessions.first { $0.key == sessionKey }?.session
        let summary = session?.pulls
        let canOpen = computer.observed.access != .read && session?.abilities.contains(.openPull) == true
        Asked(queue: queue, computer: computer, reason: summary, renews: true, whenMissing: "missing") { [computer, sessionKey] in
            computer.getPulls(sessionKey, onResult: $0)
        } content: { (known: PullRequests) in
            List {
                if let onOpenPull, canOpen { Button("open_pull", action: onOpenPull).buttonStyle(SideButtonStyle()).listRowBackground(Color.clear) }
                if known.pulls.isEmpty { Text("nothing_there").font(.subheadline).foregroundStyle(Color.appMuted).listRowBackground(Color.clear) }
                ForEach(known.pulls, id: \.url) { pull in
                    if computer.observed.canFinish {
                        NavigationLink(value: ProgressPage.pull(pull.url)) { PullRow(pull: pull, action: "pull_details") }.listRowBackground(Color.clear)
                    } else {
                        Button { open(pull.url) } label: { PullRow(pull: pull, action: "open_in_browser") }.listRowBackground(Color.clear)
                    }
                }
                if known.more { Text("more_progress").font(.footnote).foregroundStyle(Color.appMuted).listRowBackground(Color.clear) }
            }
            .listStyle(.plain)
            .scrollContentBackground(.hidden)
        }
        .notice($notice)
    }

    private func open(_ address: String) {
        guard isPullPage(address), let url = URL(string: address) else {
            notice = Notice(id: "pull_not_a_page")
            return
        }
        openURL(url) { isOpened in
            if !isOpened { notice = Notice(id: "no_browser") }
        }
    }
}

private struct PullRow: View {
    let pull: PullRequest
    let action: LocalizedStringKey

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            PullAbout(pull: pull)
            Text(action).font(.footnote).foregroundStyle(Color.appAccent)
        }
        .contentShape(.rect)
    }
}

struct PullAbout: View {
    let pull: PullRequest

    var body: some View {
        VStack(alignment: .leading, spacing: 3) {
            HStack(spacing: 6) {
                PullSign(state: pull.state)
                Text(verbatim: describe(pull.state)).foregroundStyle(color(of: pull.state))
                if let added = pull.added { Text(verbatim: "+\(added)").foregroundStyle(Color.appOk) }
                if let deleted = pull.deleted { Text(verbatim: "−\(deleted)").foregroundStyle(Color.appDanger) }
            }
            .font(.footnote)
            if let title = pull.title, !title.isEmpty { Text(verbatim: title).foregroundStyle(Color.appText) }
            Text(verbatim: "\(pull.repo) #\(pull.number)").font(.footnote).foregroundStyle(Color.appMuted)
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}
