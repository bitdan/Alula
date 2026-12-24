/// What one parse needs to know about the whole text, found out once so that no input takes forever.
private struct Source {
    let text: [Unicode.Scalar]
    /// The bracket that closes the one at an index, or -1. Brackets in code do not count.
    private(set) var closing: [Int]
    /// Where runs of a number of backticks start.
    private var ticks: [Int: [Int]] = [:]

    init(_ text: Text) {
        self.text = Array(text)
        closing = Array(repeating: -1, count: text.count)
        var index = 0
        while index < self.text.count {
            let length = runLength(index, "`")
            if length > 0 { ticks[length, default: []].append(index) }
            index += max(1, length)
        }
        var open: [Int] = []
        index = 0
        while index < self.text.count {
            switch self.text[index] {
            case "\\": index += 1
            case "`": index = endOfCode(index) - 1
            case "[": open.append(index)
            case "]": if let start = open.popLast() { closing[start] = index }
            default: break
            }
            index += 1
        }
    }

    func at(_ index: Int) -> Unicode.Scalar? {
        text.indices.contains(index) ? text[index] : nil
    }

    func runLength(_ index: Int, _ mark: Unicode.Scalar) -> Int {
        var end = index
        while end < text.count && text[end] == mark { end += 1 }
        return end - index
    }

    /// Behind the code that starts here. Behind the backticks alone when nothing closes them.
    func endOfCode(_ index: Int) -> Int {
        let length = runLength(index, "`")
        let starts = ticks[length] ?? []
        var (low, high) = (0, starts.count)
        while low < high {
            let middle = (low + high) / 2
            if starts[middle] < index + length { low = middle + 1 } else { high = middle }
        }
        return low < starts.count ? starts[low] + length : index + length
    }

    func starts(with prefix: String, at index: Int) -> Bool {
        let prefix = prefix.unicodeScalars
        return index + prefix.count <= text.count && zip(text[index...], prefix).allSatisfy { $0 == $1 }
    }
}

private struct Piece {
    var text: Text
    var style: Span
    /// For a run of `*`, `_` or `~` that may still turn out to be a mark.
    var mark: Unicode.Scalar?
    var canOpen = false
    var canClose = false
}

/// How far back a closing mark looks for the one that opens it.
private let maxOpenMarks = 50

func parseSpans(_ text: Text) -> [Span] {
    var spans: [Span] = []
    for piece in parsePieces(text, link: nil, depth: 0) where !piece.text.isEmpty {
        var span = piece.style
        if var last = spans.last {
            let written = last.text
            last.text = ""
            if last == span {
                spans[spans.count - 1].text = written + string(piece.text)
                continue
            }
        }
        span.text = string(piece.text)
        spans.append(span)
    }
    return spans
}

private func parsePieces(_ whole: Text, link: String?, depth: Int) -> [Piece] {
    let source = Source(whole)
    let text = source.text
    let style = Span(text: "", link: link)
    var pieces: [Piece] = []
    var plain: [Unicode.Scalar] = []
    func endPlain() {
        if !plain.isEmpty { pieces.append(Piece(text: Text(plain), style: style)) }
        plain = []
    }
    func addLink(_ url: Text) {
        endPlain()
        var linked = style
        linked.link = string(url)
        pieces.append(Piece(text: url, style: linked))
    }

    var index = 0
    while index < text.count {
        let character = text[index]
        switch character {
        case "\\":
            if let next = source.at(index + 1), isAsciiPunctuation(next) {
                plain.append(next)
                index += 2
                continue
            }
        case "`":
            let length = source.runLength(index, "`")
            let end = source.endOfCode(index)
            if end == index + length {
                plain += text[index..<end]
            } else {
                endPlain()
                var code = style
                code.isCode = true
                pieces.append(Piece(text: trimCode(text[(index + length)..<(end - length)]), style: code))
            }
            index = end
            continue
        case "[", "!":
            let open = character == "[" ? index : index + 1
            if source.at(open) == "[", link == nil, depth == 0, let target = readTarget(source, after: source.closing[open]) {
                endPlain()
                let label = text[(open + 1)..<source.closing[open]]
                pieces += parsePieces(label.isBlank ? Text(target.url.unicodeScalars) : label, link: target.url, depth: depth + 1)
                index = target.end
                continue
            }
        case "<":
            let end = urlEnd(source, index + 1)
            if link == nil && end > index + 1 && source.at(end) == ">" {
                addLink(text[(index + 1)..<end])
                index = end + 1
                continue
            }
            let length = lineBreak(source, index)
            if length > 0 {
                plain.append("\n")
                index += length
                continue
            }
        case "h":
            let isInWord = source.at(index - 1).map { $0.isASCII && $0.properties.isAlphabetic || ("0"..."9").contains($0) } ?? false
            let end = urlEnd(source, index)
            if link == nil && !isInWord && end > index {
                let url = trimUrl(text[index..<end])
                addLink(url)
                index += url.count
                continue
            }
        case "&":
            if let (meaning, length) = readEntity(source, index) {
                plain.append(meaning)
                index += length
                continue
            }
        case "*", "_", "~":
            let length = source.runLength(index, character)
            if character == "~" && length != 2 {
                plain += text[index..<(index + length)]
            } else {
                endPlain()
                pieces.append(markPiece(source, index, length, style))
            }
            index += length
            continue
        default:
            break
        }
        plain.append(character)
        index += 1
    }
    endPlain()
    pairMarks(&pieces)
    return pieces
}

/// Decides by its neighbors whether a run of marks may open or close something.
private func markPiece(_ source: Source, _ index: Int, _ length: Int, _ style: Span) -> Piece {
    let before = kind(of: source.at(index - 1))
    let after = kind(of: source.at(index + length))
    // CommonMark wants a space where a mark touches punctuation on its inside. Chinese has none, and
    // would lose the bold in **“重点”**是, so its characters count as well.
    let opens = after != .space && (after != .punctuation || before != .letter)
    let closes = before != .space && (before != .punctuation || after != .letter)
    let isInWord = source.text[index] == "_" && opens && closes
    return Piece(
        text: source.text[index..<(index + length)],
        style: style,
        mark: source.text[index],
        canOpen: opens && (!isInWord || before == .punctuation),
        canClose: closes && (!isInWord || after == .punctuation)
    )
}

private func pairMarks(_ pieces: inout [Piece]) {
    var open: [Int] = []
    for index in pieces.indices {
        guard let mark = pieces[index].mark else { continue }
        while pieces[index].canClose && !pieces[index].text.isEmpty {
            let closer = pieces[index]
            let found = open.indices.suffix(maxOpenMarks).last { candidate in
                let opener = pieces[open[candidate]]
                let isEither = opener.canClose || closer.canOpen
                let (one, other) = (opener.text.count, closer.text.count)
                // Keeps *a**b* from being taken apart in the wrong place.
                return opener.mark == mark && !(isEither && (one + other) % 3 == 0 && (one % 3 != 0 || other % 3 != 0))
            }
            guard let found else { break }
            let opener = open[found]
            let length = min(pieces[opener].text.count, closer.text.count) >= 2 ? 2 : 1
            for inside in (opener + 1)..<index {
                if mark == "~" {
                    pieces[inside].style.isStruck = true
                } else if length == 2 {
                    pieces[inside].style.isBold = true
                } else {
                    pieces[inside].style.isItalic = true
                }
            }
            pieces[opener].text = pieces[opener].text.dropFirst(length)
            pieces[index].text = pieces[index].text.dropFirst(length)
            open.removeSubrange((pieces[opener].text.isEmpty ? found : found + 1)...)
        }
        if pieces[index].canOpen && !pieces[index].text.isEmpty { open.append(index) }
    }
}

private let maxUrl = 2000

/// Reads `(url "title")` behind the bracket at `bracket`.
private func readTarget(_ source: Source, after bracket: Int) -> (url: String, end: Int)? {
    if bracket < 0 || source.at(bracket + 1) != "(" { return nil }
    var index = bracket + 2
    while source.at(index) == " " { index += 1 }
    var url: [Unicode.Scalar] = []
    if source.at(index) == "<" {
        index += 1
        while let character = source.at(index), character != ">", character != "\n", url.count < maxUrl {
            url.append(character)
            index += 1
        }
        if source.at(index) != ">" { return nil }
        index += 1
    } else {
        var depth = 0
        while var character = source.at(index), !isSpace(character), url.count < maxUrl {
            if character == "\\", let next = source.at(index + 1), isAsciiPunctuation(next) {
                character = next
                index += 1
            } else if character == "(" {
                depth += 1
            } else if character == ")" {
                if depth == 0 { break }
                depth -= 1
            }
            url.append(character)
            index += 1
        }
    }
    while let character = source.at(index), isSpace(character) { index += 1 }
    if let quote = source.at(index), quote == "\"" || quote == "'" {
        guard let end = source.text[(index + 1)...].firstIndex(of: quote) else { return nil }
        index = end + 1
        while source.at(index) == " " { index += 1 }
    }
    return source.at(index) == ")" && !url.isEmpty ? (string(Text(url)), index + 1) : nil
}

/// Behind an address that starts here, or the same index when none does. Only ASCII, so that Chinese may follow at once.
private func urlEnd(_ source: Source, _ index: Int) -> Int {
    guard let start = ["https://", "http://"].first(where: { source.starts(with: $0, at: index) }) else { return index }
    var end = index + start.count
    while let character = source.at(end), ("!"..."~").contains(character), character != "<", character != ">", character != "`" { end += 1 }
    return end > index + start.count ? end : index
}

/// Without what more likely belongs to the sentence.
private func trimUrl(_ url: Text) -> Text {
    var url = url
    var surplus = url.count { $0 == ")" } - url.count { $0 == "(" }
    while let last = url.last {
        if last == ")" && surplus > 0 { surplus -= 1 } else if !".,;:!?'\"*_~|".unicodeScalars.contains(last) { break }
        url = url.dropLast()
    }
    return url
}

/// The length of a `<br>` that starts here, or 0.
private func lineBreak(_ source: Source, _ index: Int) -> Int {
    let marks = ["<br>", "<br/>", "<br />", "<BR>", "<BR/>", "<BR />"]
    return marks.first { source.starts(with: $0, at: index) }?.count ?? 0
}

private let entities: [String: Unicode.Scalar] = ["amp": "&", "lt": "<", "gt": ">", "quot": "\"", "apos": "'", "nbsp": "\u{a0}"]

/// What an entity stands for, and its length.
private func readEntity(_ source: Source, _ index: Int) -> (Unicode.Scalar, Int)? {
    guard let end = ((index + 2)...(index + 10)).first(where: { source.at($0) == ";" }) else { return nil }
    let name = string(source.text[(index + 1)..<end])
    let length = end + 1 - index
    guard name.hasPrefix("#") else { return entities[name].map { ($0, length) } }
    let isHex = name.hasPrefix("#x") || name.hasPrefix("#X")
    let digits = name.dropFirst(isHex ? 2 : 1)
    guard digits.allSatisfy(\.isHexDigit), let code = UInt32(digits, radix: isHex ? 16 : 10), code > 0 else { return nil }
    return Unicode.Scalar(code).map { ($0, length) }
}

private func trimCode(_ code: Text) -> Text {
    let text = Text(code.map { $0 == "\n" ? " " : $0 })
    return text.first == " " && text.last == " " && !text.isBlank ? text.dropFirst().dropLast() : text
}

private enum Kind {
    case space
    case punctuation
    case letter
    case chinese
}

private func kind(of character: Unicode.Scalar?) -> Kind {
    guard let character, !isSpace(character) else { return .space }
    if isAsciiPunctuation(character) { return .punctuation }
    switch character.value {
    case 0x2010...0x205e, 0x3001...0x3003, 0x3008...0x301f, 0xff01...0xff0f, 0xff1a...0xff20, 0xff3b...0xff40, 0xff5b...0xff65:
        return .punctuation
    case 0x2e80...0xd7ff, 0xf900...0xfaff, 0xff00...0xffef:
        return .chinese
    default:
        return .letter
    }
}

private func isAsciiPunctuation(_ character: Unicode.Scalar) -> Bool {
    switch character {
    case "!"..."/", ":"..."@", "["..."`", "{"..."~": true
    default: false
    }
}
