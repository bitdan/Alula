import AlulaMarkdown
import AlulaProtocol
import AlulaSync
import SwiftUI

/// Earlier entries are asked for when this many items are left above.
private let loadAhead = 12
private let endId = "end"

struct ConversationPane: View {
    let queue: LogicQueue
    let computer: Computer
    let sessionKey: String
    let local: LocalSession?
    @Binding var anchor: String?
    /// Nil until they were made for the first time.
    @State private var items: [ChatItem]?
    @State private var builder = ChatItems()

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
                if let items {
                    if items.isEmpty {
                        placeholder("empty_conversation")
                    } else {
                        ItemList(queue: queue, computer: computer, sessionKey: sessionKey, view: view, items: items, isOnline: isOnline, canQuote: canQuote, anchor: $anchor)
                    }
                }
            } else {
                placeholder(view?.state == .missing ? "missing" : isOnline ? "loading" : "no_copy")
            }
        }
        // Also set when newer content came meanwhile: otherwise nothing would show while a lot arrives.
        .task(id: content) { items = await builder.build(content) }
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
    let items: [ChatItem]
    let isOnline: Bool
    let canQuote: Bool
    @Binding var anchor: String?
    /// The item at the bottom of the screen. The list keeps it there while others change above and below
    /// it, so staying at `endId` means following what is written.
    @State private var position: String?
    @State private var whole: Entry?
    @State private var selecting: Message?
    @State private var notice: Notice?

    init(
        queue: LogicQueue, computer: Computer, sessionKey: String, view: ConversationView?,
        items: [ChatItem], isOnline: Bool, canQuote: Bool, anchor: Binding<String?>
    ) {
        self.queue = queue
        self.computer = computer
        self.sessionKey = sessionKey
        self.view = view
        self.items = items
        self.isOnline = isOnline
        self.canQuote = canQuote
        _anchor = anchor
        let last = anchor.wrappedValue
        _position = State(initialValue: items.contains { $0.id == last } ? last : endId)
    }

    var body: some View {
        let isFollowing = position == nil || position == endId
        ScrollView {
            LazyVStack(spacing: 0) {
                ForEach(items) { item in
                    ItemView(content: item.content, isOnline: isOnline, actions: actions)
                        .frame(maxWidth: 820, alignment: .leading)
                        .padding(.horizontal, 16)
                        .padding(.vertical, 7)
                        .contextMenu { if item.isMessage { menu(of: item) } }
                }
                Color.clear.frame(height: 1).id(endId).accessibilityHidden(true)
            }
            .scrollTargetLayout()
        }
        .scrollPosition(id: $position, anchor: .bottom)
        .defaultScrollAnchor(.bottom)
        .scrollDismissesKeyboard(.interactively)
        .overlay(alignment: .top) {
            if view?.isLoadingEarlier == true { Text("loading_earlier").font(.footnote).foregroundStyle(Color.appMuted).modifier(Pill(border: .appBorder)) }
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
        .onChange(of: position) { anchor = isFollowing ? nil : position }
        // Whoever sends something wants to see it.
        .onChange(of: newestOutgoing) { if newestOutgoing != nil { position = endId } }
        .task(id: earlierThan) { await loadEarlier() }
        .notice($notice)
        .sheet(item: $whole) { WholeText(entry: $0) }
        .sheet(item: $selecting) { message in SelectText(content: message.text, onQuote: canQuote ? { quote($0) } : nil) }
    }

    @ViewBuilder private func menu(of item: ChatItem) -> some View {
        Button("copy", systemImage: "square.on.square") { UIPasteboard.general.string = message(of: item)?.text }
        if canQuote { Button("quote", systemImage: "text.quote") { if let message = message(of: item) { quote(message.text) } } }
        Button("select_text", systemImage: "selection.pin.in.out") { selecting = message(of: item) }
    }

    private func quote(_ text: String) {
        queue.post { [computer, sessionKey] in computer.addQuote(sessionKey, text) }
    }

    /// A long answer is many items, but one message.
    private func message(of item: ChatItem) -> Message? {
        let entry = view?.conversation?.entries.last { item.id == $0.id || item.id.hasPrefix($0.id + "/") }
        return entry.map { Message(id: $0.id, text: $0.kind == .user ? $0.text : plainText(parseMarkdown($0.text))) }
    }

    private var newestOutgoing: String? {
        items.last { if case .outgoing = $0.content { true } else { false } }?.id
    }

    /// The first entry, when those before it are wanted now.
    private var earlierThan: String? {
        guard let view, let conversation = view.conversation, conversation.more, view.state == .current, !view.isLoadingEarlier else { return nil }
        let isNear = items.prefix(loadAhead).contains { $0.id == position } || (position == endId && items.count < loadAhead)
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
