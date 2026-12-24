// The Markdown that agents write: CommonMark with tables, task lists, strikethrough and bare links.
// Left out: HTML, footnotes and links defined elsewhere, which are shown as they are typed. A line
// break inside a paragraph stays one, because that is how a chat is read.

public indirect enum Block: Equatable, Sendable {
    case paragraph([Span])
    case heading(level: Int, [Span])
    case code(language: String, String)
    case quote([Block])
    /// `start` is the number of the first item, nil for bullets.
    case items(start: Int?, [Item])
    /// The first row is the head. Every row has the same number of cells.
    case table([[[Span]]])
    case rule
}

/// `isDone` is nil unless the item is a task.
public struct Item: Equatable, Sendable {
    public var isDone: Bool?
    public var blocks: [Block]
}

/// Text that looks the same from its beginning to its end.
public struct Span: Equatable, Sendable {
    public var text: String
    public var isBold = false
    public var isItalic = false
    public var isStruck = false
    public var isCode = false
    public var link: String?
}

/// Unicode scalars in an array: every mark is ASCII, and an index into a `String` is slow and never a number.
typealias Text = ArraySlice<Unicode.Scalar>

public func parseMarkdown(_ source: String) -> [Block] {
    parseBlocks(splitLines(Text(source.unicodeScalars)), depth: 0)
}

func splitLines(_ text: Text) -> [Text] {
    text.split(separator: "\n", omittingEmptySubsequences: false).map { $0.last == "\r" ? $0.dropLast() : $0 }
}

/// Deeper than this, marks are plain text.
private let maxDepth = 16

private struct Marker {
    var number: Int?
    var contentIndent: Int
    var isEmpty: Bool
}

private func parseBlocks(_ lines: [Text], depth: Int) -> [Block] {
    var blocks: [Block] = []
    var at = 0
    while at < lines.count {
        let line = lines[at]
        if line.isBlank {
            at += 1
        } else if let fence = openingFence(of: line) {
            let end = lines.indices.dropFirst(at + 1).first { closes(lines[$0], fence) } ?? lines.count
            let indent = indentation(of: line)
            let code = lines[(at + 1)..<end].map { string(withoutIndent($0, indent)) }.joined(separator: "\n")
            let language = line.trimmed.dropFirst(fence.count).trimmed.prefix { $0 != " " }
            blocks.append(.code(language: string(language), code))
            at = end + 1
        } else if headingLevel(line) > 0 {
            let level = headingLevel(line)
            let text = line.trimmed.dropFirst(level).trimmed
            let withoutEnd = text.trimmingEnd { $0 == "#" }
            let isClosed = withoutEnd.last.map(isSpace) ?? true
            blocks.append(.heading(level: level, parseSpans(isClosed ? withoutEnd.trimmed : text)))
            at += 1
        } else if isRule(line) {
            blocks.append(.rule)
            at += 1
        } else if isQuote(line) && depth < maxDepth {
            var end = at
            while end < lines.count && (isQuote(lines[end]) || isLazy(lines, end)) { end += 1 }
            let inside = lines[at..<end].map { line in
                if !isQuote(line) { return line }
                let text = line.trimmingStart.dropFirst()
                return text.first == " " ? text.dropFirst() : text
            }
            blocks.append(.quote(parseBlocks(inside, depth: depth + 1)))
            at = end
        } else if let first = listMarker(of: line), depth < maxDepth {
            var items: [Item] = []
            var next: Marker? = first
            while let marker = next {
                let end = endOfItem(lines, at, marker)
                items.append(parseItem(Array(lines[at..<end]), marker, depth))
                at = end
                next = at < lines.count && !isRule(lines[at]) ? listMarker(of: lines[at]) : nil
                if let found = next, (found.number == nil) != (first.number == nil) { next = nil }
            }
            blocks.append(.items(start: first.number, items))
        } else if isTable(lines, at) {
            let columns = tableCells(of: line).count
            var end = at + 2
            while end < lines.count && !lines[end].isBlank && !startsBlock(lines, end) { end += 1 }
            let rows = ([line] + lines[(at + 2)..<end]).map { row in
                let cells = tableCells(of: row)
                return (0..<columns).map { parseSpans($0 < cells.count ? cells[$0] : []) }
            }
            blocks.append(.table(rows))
            at = end
        } else if indentation(of: line) >= 4 {
            var end = at
            while end < lines.count && (lines[end].isBlank || indentation(of: lines[end]) >= 4) { end += 1 }
            let code = Text(lines[at..<end].map { withoutIndent($0, 4) }.joined(separator: ["\n"]))
            blocks.append(.code(language: "", string(code.trimmingEnd(isSpace))))
            at = end
        } else {
            var end = at + 1
            while end < lines.count && !lines[end].isBlank && underlineLevel(lines[end]) == 0 && !startsBlock(lines, end) { end += 1 }
            let paragraph = lines[at..<end].map { line in
                let text = line.trimmed
                return text.last == "\\" ? text.dropLast() : text
            }
            let text = parseSpans(Text(paragraph.joined(separator: ["\n"])))
            let level = end < lines.count ? underlineLevel(lines[end]) : 0
            blocks.append(level > 0 ? .heading(level: level, text) : .paragraph(text))
            at = level > 0 ? end + 1 : end
        }
    }
    return blocks
}

private func parseItem(_ lines: [Text], _ marker: Marker, _ depth: Int) -> Item {
    var first = lines[0].dropFirst(marker.contentIndent)
    var isDone: Bool?
    if first.starts(with: "[ ] ".unicodeScalars) {
        isDone = false
    } else if first.starts(with: "[x] ".unicodeScalars) || first.starts(with: "[X] ".unicodeScalars) {
        isDone = true
    }
    if isDone != nil { first = first.dropFirst(4) }
    let rest = lines.dropFirst().map { withoutIndent($0, marker.contentIndent) }
    return Item(isDone: isDone, blocks: parseBlocks([first] + rest, depth: depth + 1))
}

/// Lines that are indented as far as its text belong to an item, also after an empty line.
private func endOfItem(_ lines: [Text], _ start: Int, _ marker: Marker) -> Int {
    var end = start + 1
    while end < lines.count {
        if lines[end].isBlank {
            guard let next = lines.indices.dropFirst(end).first(where: { !lines[$0].isBlank }) else { return end }
            if indentation(of: lines[next]) < marker.contentIndent {
                return listMarker(of: lines[next]) != nil ? next : end
            }
            end = next
        } else if indentation(of: lines[end]) < marker.contentIndent && (listMarker(of: lines[end]) != nil || !isLazy(lines, end)) {
            return end
        }
        end += 1
    }
    return end
}

/// Goes on with the paragraph of the line above, although a mark or an indent is missing.
private func isLazy(_ lines: [Text], _ index: Int) -> Bool {
    !lines[index].isBlank && !lines[index - 1].isBlank && !startsBlock(lines, index) && openingFence(of: lines[index - 1]) == nil
}

/// Whether a line ends the paragraph above it.
private func startsBlock(_ lines: [Text], _ index: Int) -> Bool {
    let line = lines[index]
    // Otherwise a line that happens to begin with a year would start a list.
    if let marker = listMarker(of: line), !marker.isEmpty, (marker.number ?? 1) == 1 { return true }
    return openingFence(of: line) != nil || headingLevel(line) > 0 || isRule(line) || isQuote(line) || isTable(lines, index)
}

private func indentation(of line: Text) -> Int {
    var indent = 0
    for character in line {
        if character == " " { indent += 1 } else if character == "\t" { indent += 4 - indent % 4 } else { break }
    }
    return indent
}

/// Takes away up to `indent` columns of space.
private func withoutIndent(_ line: Text, _ indent: Int) -> Text {
    var column = 0
    var rest = line
    while column < indent, let character = rest.first, character == " " || character == "\t" {
        column += character == " " ? 1 : 4 - column % 4
        rest = rest.dropFirst()
    }
    return column > indent ? Text(Array(repeating: " ", count: column - indent) + rest) : rest
}

/// The marks that open a block of code, or nil.
func openingFence(of line: Text) -> Text? {
    let text = line.trimmingStart
    guard indentation(of: line) <= 3, let mark = text.first, mark == "`" || mark == "~" else { return nil }
    let fence = text.prefix { $0 == mark }
    return fence.count >= 3 && (mark == "~" || !text.dropFirst(fence.count).contains("`")) ? fence : nil
}

func closes(_ line: Text, _ fence: Text) -> Bool {
    let text = line.trimmed
    return indentation(of: line) <= 3 && text.count >= fence.count && text.allSatisfy { $0 == fence.first }
}

private func headingLevel(_ line: Text) -> Int {
    if indentation(of: line) > 3 { return 0 }
    let text = line.trimmingStart
    let level = text.prefix { $0 == "#" }.count
    return (1...6).contains(level) && (text.dropFirst(level).first.map(isSpace) ?? true) ? level : 0
}

/// A line of `===` or `---` makes a heading of the paragraph above it. Fewer marks may be an item that is still being written.
private func underlineLevel(_ line: Text) -> Int {
    let text = line.trimmed
    if indentation(of: line) > 3 || text.count < 3 { return 0 }
    if text.allSatisfy({ $0 == "=" }) { return 1 }
    return text.allSatisfy { $0 == "-" } ? 2 : 0
}

private func isRule(_ line: Text) -> Bool {
    if indentation(of: line) > 3 { return false }
    let marks = line.filter { !isSpace($0) }
    guard marks.count >= 3, let mark = marks.first, mark == "-" || mark == "*" || mark == "_" else { return false }
    return marks.allSatisfy { $0 == mark }
}

private func isQuote(_ line: Text) -> Bool {
    indentation(of: line) <= 3 && line.trimmingStart.first == ">"
}

private func listMarker(of line: Text) -> Marker? {
    let indent = indentation(of: line)
    let text = line.trimmingStart
    guard indent <= 3, let first = text.first else { return nil }
    let digits = text.prefix { ("0"..."9").contains($0) }
    let behind = text.dropFirst(digits.count).first
    let length: Int
    if digits.isEmpty {
        guard first == "-" || first == "*" || first == "+" else { return nil }
        length = 1
    } else {
        guard digits.count <= 9, behind == "." || behind == ")" else { return nil }
        length = digits.count + 1
    }
    let rest = text.dropFirst(length)
    if let next = rest.first, !isSpace(next) { return nil }
    let spaces = indentation(of: rest)
    // More than four spaces after the mark are the indent of code inside the item.
    let gap = rest.isBlank || spaces > 4 ? 1 : spaces
    return Marker(number: Int(string(digits)), contentIndent: indent + length + gap, isEmpty: rest.isBlank)
}

private func isTable(_ lines: [Text], _ index: Int) -> Bool {
    guard index + 1 < lines.count, lines[index].contains("|") else { return false }
    let separator = lines[index + 1]
    let allowed: [Unicode.Scalar] = ["|", "-", ":", " ", "\t"]
    guard separator.contains("-"), separator.allSatisfy(allowed.contains) else { return false }
    let marks = tableCells(of: separator)
    return marks.count == tableCells(of: lines[index]).count && marks.allSatisfy { cell in
        var dashes = cell
        if dashes.first == ":" { dashes = dashes.dropFirst() }
        if dashes.last == ":" { dashes = dashes.dropLast() }
        return !dashes.isEmpty && dashes.allSatisfy { $0 == "-" }
    }
}

private func tableCells(of row: Text) -> [Text] {
    var rest = row.trimmed
    if rest.first == "|" { rest = rest.dropFirst() }
    var cells: [[Unicode.Scalar]] = [[]]
    while let character = rest.popFirst() {
        if character == "\\" && rest.first == "|" {
            cells[cells.count - 1].append("|")
            rest = rest.dropFirst()
        } else if character == "|" {
            cells.append([])
        } else {
            cells[cells.count - 1].append(character)
        }
    }
    if cells.count > 1, let last = cells.last, Text(last).isBlank { cells.removeLast() }
    return cells.map { Text($0).trimmed }
}

func string(_ text: Text) -> String {
    var scalars = String.UnicodeScalarView()
    scalars.append(contentsOf: text)
    return String(scalars)
}

func isSpace(_ character: Unicode.Scalar) -> Bool {
    character.properties.isWhitespace
}

extension Text {
    var isBlank: Bool { allSatisfy(isSpace) }
    var trimmingStart: Text { drop(while: isSpace) }
    var trimmed: Text { trimmingStart.trimmingEnd(isSpace) }

    func trimmingEnd(_ isSurplus: (Unicode.Scalar) -> Bool) -> Text {
        var text = self
        while let last = text.last, isSurplus(last) { text = text.dropLast() }
        return text
    }
}

/// What copying a whole message gives: readable text, code included, without the marks.
public func plainText(_ blocks: [Block]) -> String {
    plainText(blocks, depth: 0, between: "\n\n")
}

private func plainText(_ blocks: [Block], depth: Int, between: String) -> String {
    blocks.map { block in
        switch block {
        case .paragraph(let text), .heading(_, let text): plain(text)
        case .code(_, let text): text
        case .quote(let blocks): plainText(blocks, depth: depth, between: "\n")
        case .items(let start, let items):
            items.enumerated().map { index, item in
                String(repeating: "    ", count: depth) + mark(of: item, start: start, index: index, depth: depth) + " "
                    + plainText(item.blocks, depth: depth + 1, between: "\n")
            }.joined(separator: "\n")
        case .table(let rows): rows.map { $0.map(plain).joined(separator: "  │  ") }.joined(separator: "\n")
        case .rule: "———"
        }
    }.joined(separator: between)
}

/// What stands in front of an item.
public func mark(of item: Item, start: Int?, index: Int, depth: Int) -> String {
    if let isDone = item.isDone { return isDone ? "☑" : "☐" }
    if let start { return "\(start + index)." }
    return depth > 0 ? "◦" : "•"
}

private func plain(_ spans: [Span]) -> String {
    spans.map(\.text).joined()
}
