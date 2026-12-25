import AlulaProtocol
import Foundation

// An address that the user writes by hand. It has to come out the way the computer writes it, or the same
// address would be there twice once the computer lists it as well.

/// Nil unless it is an IP address, with or without a port. `port` is for one without.
func readWrittenAddress(_ text: String, port: String) -> String? {
    // As a Chinese keyboard writes them.
    let written = text.trimmingCharacters(in: .whitespacesAndNewlines).replacing("。", with: ".").replacing("：", with: ":")
    let hasBrackets = written.hasPrefix("[")
    let isBare = !hasBrackets && written.count { $0 == ":" } > 1
    let ip: String
    let rest: Substring
    if hasBrackets {
        guard let end = written.firstIndex(of: "]"), let six = readIpv6(written[..<end].dropFirst()) else { return nil }
        ip = "[\(six)]"
        rest = written[written.index(after: end)...]
    } else if isBare {
        guard let six = readIpv6(written[...]) else { return nil }
        ip = "[\(six)]"
        rest = ""
    } else {
        let host = written.prefix { $0 != ":" }
        guard isIpv4(host) else { return nil }
        ip = String(host)
        rest = written.dropFirst(host.count)
    }
    if !rest.isEmpty && !rest.hasPrefix(":") { return nil }
    let address = "\(ip):\(rest.isEmpty ? port : String(rest.dropFirst()))"
    return isAddress(address) ? address : nil
}

private func isIpv4(_ text: Substring) -> Bool {
    let parts = text.split(separator: ".", omittingEmptySubsequences: false)
    return parts.count == 4 && parts.allSatisfy { part in
        (1...3).contains(part.count) && part.allSatisfy { ("0"..."9").contains($0) } && (Int(part) ?? 256) <= 255 && (part == "0" || part.first != "0")
    }
}

/// In the usual short form of RFC 5952, or nil.
private func readIpv6(_ text: Substring) -> String? {
    let halves = text.components(separatedBy: "::")
    if halves.count > 2 { return nil }
    let sides = halves.map { $0.isEmpty ? [] : $0.components(separatedBy: ":") }
    let (before, after) = (sides[0], sides.count == 2 ? sides[1] : [])
    let missing = 8 - before.count - after.count
    if halves.count == 2 ? missing < 1 : missing != 0 { return nil }
    var groups: [UInt16] = []
    for group in before + Array(repeating: "0", count: missing) + after {
        guard (1...4).contains(group.count), group.allSatisfy(\.isHexDigit), let value = UInt16(group, radix: 16) else { return nil }
        groups.append(value)
    }
    // The longest run of zeros, the first of several, but never a single one.
    let runs = groups.indices.map { start in groups[start...].prefix { $0 == 0 }.count }
    let length = runs.max() ?? 0
    func hex(_ some: ArraySlice<UInt16>) -> String {
        some.map { String($0, radix: 16) }.joined(separator: ":")
    }
    guard length > 1, let start = runs.firstIndex(of: length) else { return hex(groups[...]) }
    return "\(hex(groups[..<start]))::\(hex(groups[(start + length)...]))"
}
