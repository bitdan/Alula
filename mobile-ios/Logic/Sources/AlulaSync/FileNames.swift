import Foundation

/// Room is left for a number, when there already is a file of that name. File systems take 255.
private let longestName = 200
private let longestExtension = 20

/// Not allowed in a name on one system or another, and the file may go on to any of them.
private let forbidden = Set("<>:\"|?*".unicodeScalars)

/// Turns a name from elsewhere into one that stays in the folder it is put in. Never empty.
public func safeFileName(_ given: String) -> String {
    let parts = given.unicodeScalars.split { $0 == "/" || $0 == "\\" }
    let last = parts.last { part in part.contains { $0 != "." && !isSpace($0) } } ?? Substring.UnicodeScalarView()
    let plain = last.filter { !isControl($0) && !isInvisible($0) }.map { forbidden.contains($0) ? "_" : $0 }
    // One that begins with a dot would be hidden from the user.
    let begun = plain.drop(while: isSpace).drop { $0 == "." }
    var name = shorten(Array(begun))
    while let end = name.last, end == "." || isSpace(end) { name.removeLast() }
    return name.isEmpty ? "file" : string(name)
}

private func string(_ scalars: some Sequence<Unicode.Scalar>) -> String {
    var text = String.UnicodeScalarView()
    text.append(contentsOf: scalars)
    return String(text)
}

private func isSpace(_ scalar: Unicode.Scalar) -> Bool {
    scalar.properties.isWhitespace
}

private func isControl(_ scalar: Unicode.Scalar) -> Bool {
    scalar.properties.generalCategory == .control
}

/// Some of these turn the direction of the text around, and make an `exe` look like a picture.
private func isInvisible(_ scalar: Unicode.Scalar) -> Bool {
    switch scalar.value {
    case 0x200b...0x200f, 0x202a...0x202e, 0x2060...0x2069, 0xfeff, 0x061c: true
    default: false
    }
}

/// Counts bytes, and keeps the extension.
private func shorten(_ name: [Unicode.Scalar]) -> [Unicode.Scalar] {
    func size(_ scalars: some Sequence<Unicode.Scalar>) -> Int { string(scalars).utf8.count }
    if size(name) <= longestName { return name }
    var ending: [Unicode.Scalar] = []
    if let dot = name.lastIndex(of: "."), size(name[(dot + 1)...]) <= longestExtension, dot + 1 < name.count { ending = Array(name[dot...]) }
    var stem = Array(name.dropLast(ending.count))
    while size(stem + ending) > longestName { stem.removeLast() }
    return stem + ending
}
