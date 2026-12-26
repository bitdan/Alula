import Foundation

// Which words stand for files, and how the text of a file is shown line by line. The cases are in
// protocol/behavior/files.json.

/// A file an agent points at. The computer decides whether it may be read.
public struct FileLink: Equatable, Hashable, Sendable {
    public var path: String
    public var line: Int?

    public init(path: String, line: Int? = nil) {
        self.path = path
        self.line = line
    }
}

/// What the target of a Markdown link says. Nil when it is not a file.
public func fileLink(_ target: String) -> FileLink? {
    var plain = target.trimmingCharacters(in: .whitespacesAndNewlines)
    if plain.hasPrefix("<") && plain.hasSuffix(">") && plain.count > 1 { plain = String(plain.dropFirst().dropLast()) }
    plain = decodePercent(plain)
    if plain.hasPrefix("file://") { plain.removeFirst("file://".count) }
    if plain.hasPrefix("./") { plain.removeFirst(2) }
    // A full path on Windows is often written like one on other systems.
    if plain.prefixMatch(of: #/\/[A-Za-z]:[\/\\]/#) != nil { plain.removeFirst() }
    return parseFile(plain)
}

/// Like `fileLink`, for `code`. Most code is not a file, so it has to look more like one.
public func fileInCode(_ text: String) -> FileLink? {
    guard let link = parseFile(text) else { return nil }
    if link.path.contains(where: { $0.isWhitespace || "()[]{}=,;'".contains($0) }) { return nil }
    let name = link.path.split(omittingEmptySubsequences: false, whereSeparator: { $0 == "/" || $0 == "\\" }).last ?? ""
    let hasFolder = name.count < link.path.count
    let isNamed = name.wholeMatch(of: #/.*\.[A-Za-z][A-Za-z0-9_+\-]{0,15}/#) != nil
    return isNamed && (hasFolder || link.line != nil) ? link : nil
}

private func parseFile(_ text: String) -> FileLink? {
    let number = text.firstMatch(of: #/(?:#L([0-9]{1,8})(?:-L?[0-9]+)?|:([0-9]{1,8})(?:[\-:][0-9]+)?)$/#)
    let path = number.map { String(text[..<$0.range.lowerBound]) } ?? text
    let line = number.flatMap { Int($0.output.1 ?? $0.output.2 ?? "") }
    // The only colon of a path is the one after a drive.
    let body = path.prefixMatch(of: #/[A-Za-z]:[\/\\]/#) == nil ? Substring(path) : path.dropFirst(2)
    let isBad = body.unicodeScalars.contains { $0.value < 32 || ":*?\"<>|`".unicodeScalars.contains($0) }
    guard let first = body.first, let last = body.last, !isBad, !body.allSatisfy(\.isWhitespace) else { return nil }
    let isFile = first != "-" && first != "#" && last != "/" && last != "\\"
    return isFile && line != 0 ? FileLink(path: path, line: line) : nil
}

/// What is not encoded properly stays as it is.
private func decodePercent(_ text: String) -> String {
    let bytes = Array(text.utf8)
    var decoded: [UInt8] = []
    var at = 0
    while at < bytes.count {
        if bytes[at] == UInt8(ascii: "%"), at + 2 < bytes.count, let high = hex(bytes[at + 1]), let low = hex(bytes[at + 2]) {
            decoded.append(high * 16 + low)
            at += 3
        } else {
            decoded.append(bytes[at])
            at += 1
        }
    }
    return String(decoding: decoded, as: UTF8.self)
}

private func hex(_ digit: UInt8) -> UInt8? {
    Character(UnicodeScalar(digit)).hexDigitValue.map(UInt8.init)
}

/// One row of a file. A very long line takes several, and only the first has the `number`.
public struct TextLine: Equatable, Sendable {
    public var number: Int?
    public var text: String
}

public func textLines(_ text: String, limit: Int = 1000) -> [TextLine] {
    if text.isEmpty { return [] }
    var lines = text.replacingOccurrences(of: "\r\n", with: "\n").components(separatedBy: "\n")
    if lines.last == "" { lines.removeLast() }
    return lines.enumerated().flatMap { index, line in
        pieces(of: line, limit: limit).enumerated().map { TextLine(number: $0.offset == 0 ? index + 1 : nil, text: $0.element) }
    }
}

private func pieces(of line: String, limit: Int) -> [String] {
    var pieces: [String] = []
    var start = line.startIndex
    repeat {
        var end = line.utf16.index(start, offsetBy: limit, limitedBy: line.endIndex) ?? line.endIndex
        // Never in the middle of a character.
        if end.samePosition(in: line.unicodeScalars) == nil { end = line.utf16.index(after: end) }
        pieces.append(String(line[start..<end]))
        start = end
    } while start < line.endIndex
    return pieces
}

public enum DiffMark: String, Sendable {
    case place
    case added
    case deleted
    case same
}

/// What a line of a diff says.
public func diffMark(_ line: String) -> DiffMark {
    if line.utf8.starts(with: "@@".utf8) { return .place }
    return switch line.utf8.first {
    case UInt8(ascii: "+"): .added
    case UInt8(ascii: "-"): .deleted
    default: .same
    }
}
