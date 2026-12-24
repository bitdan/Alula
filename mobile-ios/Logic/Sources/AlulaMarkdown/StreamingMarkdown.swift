/// A piece of a text that can be shown on its own. `index` counts from the beginning of the text.
/// A class, so that a view can tell at once that a finished part is still the same.
public final class Part: Sendable, Identifiable {
    public let index: Int
    public let blocks: [Block]

    init(index: Int, blocks: [Block]) {
        self.index = index
        self.blocks = blocks
    }

    public var id: Int { index }
}

/// Reads Markdown that is still being written. Everything up to the last empty line between two blocks is
/// read once and never again, so an update costs the same however long the text gets. Reading all parts
/// gives the same as reading the text in one piece.
public struct StreamingMarkdown: Sendable {
    private var text: [Unicode.Scalar] = []
    private var closed: [Part] = []
    /// Where the open part starts.
    private var start = 0
    /// Up to here the lines were looked at. Always the start of a line.
    private var scanned = 0
    private var fence: Text?

    public init() {}

    /// The finished parts are the same objects as the last time.
    public mutating func update(_ text: String) -> [Part] {
        let text = Array(text.unicodeScalars)
        if !text.starts(with: self.text) { self = StreamingMarkdown() }
        self.text = text
        closeParts()
        let open = text[start...]
        return open.isBlank ? closed : closed + [Part(index: closed.count, blocks: parse(open))]
    }

    private mutating func closeParts() {
        while let end = text[scanned...].firstIndex(of: "\n") {
            let line = text[scanned..<end]
            if let open = fence {
                if closes(line, open) { fence = nil }
            } else if line.isBlank {
                guard let isBoundary = nextLineStartsBlock(end + 1) else { return }
                if isBoundary { close(end + 1) }
            } else {
                fence = AlulaMarkdown.fence(of: line)
            }
            scanned = end + 1
        }
    }

    private mutating func close(_ end: Int) {
        let part = text[start..<end]
        if !part.isBlank { closed.append(Part(index: closed.count, blocks: parse(part))) }
        start = end
    }

    /// An indented line or another item may still belong to the list above. Nil while that cannot be told:
    /// the line has only just begun.
    private func nextLineStartsBlock(_ index: Int) -> Bool? {
        guard index < text.count else { return nil }
        let first = text[index]
        if isSpace(first) { return false }
        let hasNumber = ("0"..."9").contains(first)
        if !hasNumber && first != "-" && first != "*" && first != "+" { return true }
        let end = text[index...].firstIndex(of: "\n") ?? text.count
        // The longest mark is nine digits, a dot and a space.
        if end == text.count && end - index < 11 { return nil }
        let mark = text[index..<end].drop { ("0"..."9").contains($0) }
        guard let sign = mark.first, !hasNumber || sign == "." || sign == ")" else { return true }
        return !(mark.dropFirst().first.map(isSpace) ?? true)
    }
}

private func parse(_ text: Text) -> [Block] {
    parseMarkdown(string(text))
}
