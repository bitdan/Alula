import AlulaMarkdown
import AlulaProtocol
import AlulaSync

/// One item of the list. A long answer is many of them, one for each part of its Markdown: the list only
/// lays out what is on the screen, and while an answer is written only its last part changes.
struct ChatItem: Identifiable, Sendable {
    enum Content: Sendable {
        case question(String)
        case answer(Part, isPlan: Bool)
        case remark(String, isError: Bool)
        case tool(Entry, ToolDetail)
        /// The text above was cut by the computer.
        case cut(Entry)
        /// `took` in milliseconds.
        case summary(took: Int64?, tokens: Tokens?)
        case outgoing(OutgoingMessage)
        case asked(Card)
        case working(since: Int64?)
        case preparing
    }

    let id: String
    let content: Content
}

struct ChatContent: Equatable, Sendable {
    var entries: [Entry]
    var outgoing: [OutgoingMessage]
    var session: Session?
}

/// Turns the content of one conversation into items, away from the main thread, and remembers what it read.
actor ChatItems {
    private struct Known {
        var entry: Entry?
        var isLive = false
        var markdown = StreamingMarkdown()
        var items: [ChatItem] = []
    }

    private var known: [String: Known] = [:]

    func build(_ content: ChatContent) -> [ChatItem] {
        var next: [String: Known] = [:]
        let rows = buildRows(content.entries, outgoing: content.outgoing, session: content.session)
        let items = rows.flatMap { row -> [ChatItem] in
            switch row {
            case .said(let entry, let isLive):
                var it = known[row.id] ?? Known()
                if it.entry != entry || it.isLive != isLive {
                    it.entry = entry
                    it.isLive = isLive
                    it.items = describe(entry, isLive: isLive, &it.markdown)
                }
                next[row.id] = it
                return it.items
            case .outgoing(let message): return [ChatItem(id: row.id, content: .outgoing(message))]
            case .asked(let card): return [ChatItem(id: row.id, content: .asked(card))]
            case .working(let since): return [ChatItem(id: row.id, content: .working(since: since))]
            case .preparing: return [ChatItem(id: row.id, content: .preparing)]
            }
        }
        known = next
        return items
    }

    private func describe(_ entry: Entry, isLive: Bool, _ markdown: inout StreamingMarkdown) -> [ChatItem] {
        var items: [ChatItem] = []
        func add(_ id: String, _ content: ChatItem.Content) { items.append(ChatItem(id: id, content: content)) }
        switch entry.kind {
        case .user: add(entry.id, .question(entry.text))
        case .agent, .plan:
            for part in markdown.update(entry.text) { add("\(entry.id)/\(part.index)", .answer(part, isPlan: entry.kind == .plan)) }
        case .note, .error:
            if !entry.text.isEmpty { add(entry.id, .remark(entry.text, isError: entry.kind == .error)) }
        case .tool:
            if let tool = entry.tool { add(entry.id, .tool(entry, tool)) }
        }
        if entry.cut != nil && !isLive { add("\(entry.id)/cut", .cut(entry)) }
        if entry.took != nil || entry.tokens != nil { add("\(entry.id)/summary", .summary(took: entry.took, tokens: entry.tokens)) }
        return items
    }
}
