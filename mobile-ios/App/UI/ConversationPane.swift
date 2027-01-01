import AlulaMarkdown
import AlulaProtocol
import AlulaSync
import SwiftUI

/// Earlier entries are asked for when this many items are left above.
private let loadAhead = 12
private let endId = "end"

private struct ConversationBuildRequest: Equatable {
    let sessionKey: String
    let content: ChatContent
}

struct ConversationPane: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let local: LocalSession?
    @Binding var anchor: String?
    /// Goes to another session.
    let onOpen: (String) -> Void
    /// Nil until they were made for the first time.
    @State private var items: [ChatItem]?
    @State private var builder = ChatItems()
    @State private var pending: (generation: Int, content: ChatContent)?
    @State private var buildKey: String?
    @State private var buildGeneration = 0
    @State private var isBuilding = false

    var body: some View {
        let view = computer.observed.conversations[sessionKey]
        let isOnline = computer.observed.status == .online
        let outgoing = computer.observed.outbox.filter { $0.sessionKey == sessionKey }
        let entries = view?.conversation?.entries
        let session = local.flatMap { $0.isGone ? nil : $0.session }
        // A session out of the history is empty until its agent has read it back.
        let isReadingBack = isOnline && entries?.isEmpty == true && session?.state == .idle && session?.record != nil
        let canQuote = session != nil && computer.observed.access != .read
        let content = ChatContent(entries: entries ?? [], outgoing: outgoing, session: session)
        ZStack {
            Color.appBackground
            if entries != nil && !isReadingBack || !outgoing.isEmpty {
                if buildKey == sessionKey, let items {
                    if items.isEmpty {
                        placeholder("empty_conversation")
                    } else {
                        ItemList(
                            queue: queue, computer: computer, sessionKey: sessionKey, view: view, session: session,
                            items: items, isOnline: isOnline, canQuote: canQuote, anchor: $anchor, onOpen: onOpen
                        )
                    }
                }
            } else {
                placeholder(view?.state == .missing ? "missing" : isOnline ? "loading" : "no_copy")
            }
        }
        .onChange(of: ConversationBuildRequest(sessionKey: sessionKey, content: content), initial: true) { _, current in
            enqueue(current)
        }
    }

    // Build one snapshot at a time, coalescing updates while it runs.
    private func enqueue(_ current: ConversationBuildRequest) {
        if buildKey != current.sessionKey {
            buildKey = current.sessionKey
            buildGeneration += 1
            items = nil
        }
        pending = (buildGeneration, current.content)
        guard !isBuilding else { return }
        isBuilding = true
        Task {
            while let request = pending {
                pending = nil
                let next = await builder.build(request.content)
                if request.generation == buildGeneration { items = next }
            }
            isBuilding = false
        }
    }

    private func placeholder(_ key: String) -> some View {
        Text(text(key)).foregroundStyle(Color.appMuted).multilineTextAlignment(.center).padding(24)
    }
}

/// The text of a whole message, to take parts of.
private struct Message: Identifiable {
    let id: String
    let text: String
}

private extension ChatItem {
    var isMessage: Bool {
        switch content {
        case .question, .answer: true
        default: false
        }
    }
}

private struct ItemList: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let view: ConversationView?
    let session: Session?
    let items: [ChatItem]
    let isOnline: Bool
    let canQuote: Bool
    @Binding var anchor: String?
    let onOpen: (String) -> Void
    /// The item at the bottom of the screen. The list keeps it there while others change above and below
    /// it, so staying at `endId` means following what is written.
    @State private var position: String?
    @State private var whole: Entry?
    @State private var selecting: Message?
    @State private var notice: Notice?
    @State private var isForking = false
    @State private var reverting: Entry?
    @State private var isReverting = false
    @State private var exporting: ExportFile?
    @State private var forwarding: ForwardMessage?
    @State private var viewed: ViewedPictures?
    @Environment(\.loadsPictures) private var loadsPictures

    init(
        queue: LogicQueue, computer: Computer, sessionKey: String, view: ConversationView?, session: Session?,
        items: [ChatItem], isOnline: Bool, canQuote: Bool, anchor: Binding<String?>, onOpen: @escaping (String) -> Void
    ) {
        self.queue = queue
        self.computer = computer
        self.sessionKey = sessionKey
        self.view = view
        self.session = session
        self.items = items
        self.isOnline = isOnline
        self.canQuote = canQuote
        self.onOpen = onOpen
        _anchor = anchor
        let last = anchor.wrappedValue
        // Let defaultScrollAnchor lay out the first page before targeting the lazy stack's end marker.
        _position = State(initialValue: items.contains { $0.id == last } ? last : nil)
    }

    private var isFollowing: Bool { position == nil || position == endId }

    var body: some View {
        let isAskingToRevert = Binding { reverting != nil } set: { if !$0 { reverting = nil } }
        // Whoever may only read can not quote either.
        let places: Set<String> = canQuote ? forkable(view?.conversation?.entries ?? [], session?.fork ?? .nowhere) : []
        ScrollView {
            LazyVStack(spacing: 0) {
                ForEach(items) { item in
                    ItemView(content: item.content, isOnline: isOnline, actions: actions, fork: forkState(of: item, places))
                        .frame(maxWidth: 820, alignment: .leading)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 7)
                        .contextMenu { if item.isMessage { menu(of: item, places) } }
                }
                Color.clear.frame(height: 1).id(endId).accessibilityHidden(true)
            }
            .scrollTargetLayout()
        }
        .environment(\.pictures, pictures)
        .accessibilityIdentifier("conversation_list")
        .scrollPosition(id: $position, anchor: .bottom)
        .defaultScrollAnchor(.bottom)
        .scrollDismissesKeyboard(.interactively)
        .overlay(alignment: .top) {
            if isReverting || view?.isLoadingEarlier == true {
                Text(isReverting ? "reverting" : "loading_earlier").font(.footnote).foregroundStyle(Color.appMuted).modifier(Pill(border: .appBorder))
            }
        }
        .overlay(alignment: .bottom) {
            if !isFollowing {
                let isAsked = items.contains { if case .asked = $0.content { true } else { false } }
                Button(isAsked ? "waiting_for_you" : "latest", systemImage: "arrow.down") { position = endId }
                    .font(.subheadline)
                    .foregroundStyle(Color.appText)
                    .modifier(Pill(border: isAsked ? .appAccent : .appBorder))
            }
        }
        .onChange(of: anchor) { _, entry in
            guard let entry, entry != position else { return }
            if let match = items.first(where: { $0.id == entry || $0.id.hasPrefix(entry + "/") }) {
                position = match.id
            }
        }
        .onChange(of: position) { anchor = isFollowing ? nil : position }
        // Whoever sends something wants to see it.
        .onChange(of: newestOutgoing) { if newestOutgoing != nil { position = endId } }
        .task(id: earlierThan) { await loadEarlier() }
        .alert("revert_confirm", isPresented: isAskingToRevert, presenting: reverting) { entry in
            Button("revert", role: .destructive) { Task { await revert(entry) } }
            Button("cancel", role: .cancel) {}
        } message: { entry in
            Text(verbatim: explain(entry))
        }
        .notice($notice)
        .fullScreenCover(item: $viewed) { PictureViewer(pictures: pictures, viewed: $0) }
        .sheet(item: $exporting) { $0 }
        .sheet(item: $forwarding) { ForwardView(queue: queue, message: $0) }
        .sheet(item: $whole) { WholeText(entry: $0) }
        .sheet(item: $selecting) { message in SelectText(content: message.text, onQuote: canQuote ? { quote($0) } : nil) }
    }

    private var pictures: Pictures {
        Pictures(queue: queue, computer: computer, sessionKey: sessionKey, canLoad: isOnline && view?.state == .current, isAutomatic: loadsPictures) { entry, index in
            viewed = picturesFrom(entry, index)
        }
    }

    /// All pictures of the conversation that can be looked at, from the one at `index` of `entry` on.
    private func picturesFrom(_ entry: String, _ index: Int) -> ViewedPictures? {
        let unsent = items.compactMap { item -> (String, [EntryImage])? in
            if case .outgoing(let message) = item.content { (message.id, message.images.map { EntryImage.here($0.picture) }) } else { nil }
        }
        return viewedPictures((view?.conversation?.entries ?? []).map { ($0.id, $0.images) } + unsent, entry, index)
    }

    @ViewBuilder private func menu(of item: ChatItem, _ places: Set<String>) -> some View {
        if let entry = entry(of: item) {
            let images = availablePictures(entry.id, entry.images)
            if canQuote {
                Button("quote", systemImage: "text.quote") { withMessage(entry) { quote($0.text.isEmpty ? text("picture") : $0.text) } }
            }
            if !entry.text.isEmpty {
                Button("copy", systemImage: "square.on.square") { withMessage(entry) { UIPasteboard.general.string = $0.text } }
                Button("select_text", systemImage: "selection.pin.in.out") { withMessage(entry) { selecting = $0 } }
            }
            if images.count == entry.images.count {
                Button("forward", systemImage: "arrowshape.turn.up.right") {
                    withMessage(entry) { forwarding = ForwardMessage(words: $0.text, pictures: pictures, images: images) }
                }
            }
            if images.count == 1, let one = images.first {
                pictureActions(one)
            } else if images.count > 1 {
                ForEach(images.indices, id: \.self) { index in
                    Menu(text("image", index + 1)) { pictureActions(images[index]) }
                }
            }
            if places.contains(entry.id) {
                Button("fork_here", systemImage: "arrow.triangle.branch") { Task { await fork(entry) } }.disabled(!canFork)
            }
        }
        if canQuote, computer.observed.canFinish, let entry = entry(of: item), entry.canRevert {
            let isPossible = isOnline && !isReverting && session?.abilities.contains(.revert) == true
            Button(role: .destructive) { reverting = entry } label: {
                Label("revert_here", systemImage: "arrow.uturn.backward")
                if !isPossible { Text("revert_not_now") }
            }
            .disabled(!isPossible)
        }
    }

    /// Which one, how much goes, and what stays.
    private func explain(_ entry: Entry) -> String {
        let question = entry.text.count > 120 ? "\(entry.text.prefix(120))…" : entry.text
        let count = questionsFrom(view?.conversation?.entries ?? [], entry.id)
        return [question, text("revert_detail", count), text("revert_keeps_files")].joined(separator: "\n\n")
    }

    private func revert(_ entry: Entry) async {
        if isReverting { return }
        isReverting = true
        defer { isReverting = false }
        let result: ActionResult = await queue.ask { [computer, sessionKey] in computer.revertSession(sessionKey, entry.id, onResult: $0) }
        if result != .done { notice = Notice(id: fullReason(of: result, whenMissing: "revert_gone")) }
    }

    private func entry(of item: ChatItem) -> Entry? {
        view?.conversation?.entries.last { item.id == $0.id || item.id.hasPrefix($0.id + "/") }
    }

    private func quote(_ text: String) {
        queue.post { [computer, sessionKey] in computer.addQuote(sessionKey, text) }
    }

    @ViewBuilder private func pictureActions(_ one: ViewedPicture) -> some View {
        Button("copy_picture", systemImage: "square.on.square") { usePicture(one, .copy) }
        Button("picture_save", systemImage: "square.and.arrow.down") { usePicture(one, .save) }
        Button("save_as", systemImage: "folder") { usePicture(one, .export) }
    }

    private enum PictureAction { case save, export, copy }

    private func usePicture(_ one: ViewedPicture, _ action: PictureAction) {
        Task {
            let result = await pictures.get(one.entry, one.picture, .full)
            guard case .got(let bytes) = result else { return notice = Notice(id: NoPicture(result)?.reason ?? "picture_failed") }
            switch action {
            case .save:
                switch await savePicture(one.picture.id, bytes) {
                case .saved: notice = Notice(id: "picture_saved")
                case .refused: notice = Notice(id: "picture_save_refused")
                case .failed: notice = Notice(id: "picture_not_saved")
                }
            case .export:
                guard let file = await writeShared(one.picture.id, bytes) else { return notice = Notice(id: "picture_not_shared") }
                exporting = ExportFile(file: file)
            case .copy:
                notice = Notice(id: await copyPicture(bytes))
            }
        }
    }

    /// A long answer is many items, but one message. Fetch truncated entries before using their text.
    private func withMessage(_ entry: Entry, perform: @escaping @MainActor (Message) -> Void) {
        Task {
            var full = entry
            if entry.cut != nil {
                let fetched: Entry? = await queue.ask { [computer, sessionKey] in computer.fetchEntry(sessionKey, entry.id, onResult: $0) }
                guard let fetched else { return notice = Notice(id: "load_failed") }
                full = fetched
            }
            perform(Message(id: entry.id, text: full.kind == .user ? full.text : plainText(parseMarkdown(full.text))))
        }
    }

    private var newestOutgoing: String? {
        items.last { if case .outgoing = $0.content { true } else { false } }?.id
    }

    /// The first entry, when those before it are wanted now.
    private var earlierThan: String? {
        guard let view, let conversation = view.conversation, conversation.more, view.state == .current, !view.isLoadingEarlier else { return nil }
        let isNear = items.prefix(loadAhead).contains { $0.id == position } || (isFollowing && items.count < loadAhead)
        return isNear ? conversation.entries.first?.id : nil
    }

    private func loadEarlier() async {
        guard earlierThan != nil else { return }
        // Not again and again when the computer does not answer. Short enough not to be noticed.
        try? await Task.sleep(for: .milliseconds(300))
        if !Task.isCancelled { queue.post { [computer, sessionKey] in computer.loadEarlier(sessionKey) } }
    }

    private var actions: ItemActions {
        ItemActions(queue: queue, computer: computer, sessionKey: sessionKey) { [queue, computer, sessionKey] entry in
            let full: Entry? = await queue.ask { computer.fetchEntry(sessionKey, entry.id, onResult: $0) }
            if let full { whole = full } else { notice = Notice(id: "load_failed") }
        } retry: { [queue, computer] id in
            queue.post { computer.retryMessage(id) }
        } discard: { [queue, computer] id in
            queue.post { computer.discardMessage(id) }
        } copyAnswer: { last in
            Task { await copyAnswer(last) }
        } fork: { last in
            Task { await fork(last) }
        }
    }

    private func forkState(of item: ChatItem, _ places: Set<String>) -> ForkState {
        guard case .summary(let entry) = item.content, places.contains(entry.id) else { return .hidden }
        return canFork ? .enabled : .disabled
    }

    private var canFork: Bool {
        let isBusy = session?.state == .running || session?.state == .asking || session?.state == .preparing
        return isOnline && !isBusy && !isForking
    }

    private func copyAnswer(_ last: Entry) async {
        guard let said = answers(of: last.id, in: view?.conversation?.entries ?? []) else { return notice = Notice(id: "answer_not_here") }
        var texts: [String] = []
        for answer in said {
            var whole = answer
            // What the computer cut is asked for in full.
            if answer.cut != nil {
                let full: Entry? = await queue.ask { [computer, sessionKey] in computer.fetchEntry(sessionKey, answer.id, onResult: $0) }
                guard let full else { return notice = Notice(id: "load_failed") }
                whole = full
            }
            texts.append(whole.text.trimmingCharacters(in: .whitespacesAndNewlines))
        }
        UIPasteboard.general.string = texts.joined(separator: "\n\n")
    }

    private func fork(_ last: Entry) async {
        if isForking { return }
        isForking = true
        defer { isForking = false }
        let answer: Answer<String> = await queue.ask { [computer, sessionKey] in computer.forkSession(sessionKey, last.id, onResult: $0) }
        switch answer {
        case .got(let key): onOpen(key)
        case .failed(let result): notice = describe(result)
        }
    }
}

private struct Pill: ViewModifier {
    let border: Color

    func body(content: Content) -> some View {
        content
            .padding(.horizontal, 14)
            .frame(minHeight: 40)
            .background(Color.appBackground, in: .capsule)
            .overlay(Capsule().strokeBorder(border))
            .shadow(color: .black.opacity(0.18), radius: 5, y: 2)
            .padding(12)
    }
}
