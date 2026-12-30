import Foundation

private let prefix = "alula://pair"
/// As many as a pairing link may have, and as many as are kept.
public let maxAddresses = 8

public struct PairingLink: Sendable, CustomStringConvertible {
    public let publicKey: [UInt8]
    public let secret: String
    public let addresses: [String]

    /// Without the secret, which must not end up in a log.
    public var description: String { "PairingLink(\(addresses))" }
}

public enum PairingLinkError: Error, Equatable {
    case notALink
    case olderVersion
    case newerVersion
    case damaged
}

/// Reads `alula://pair?v=3&k=…&s=…&a=…`.
public func parsePairingLink(_ text: String) throws(PairingLinkError) -> PairingLink {
    let link = text.trimmingCharacters(in: .whitespacesAndNewlines)
    var query = link.dropFirst(prefix.count)
    if query.first == "/" { query = query.dropFirst() }
    guard link.prefix(prefix.count).lowercased() == prefix, query.first == "?", query.count > 1 else { throw .notALink }
    var values: [String: String] = [:]
    for pair in query.dropFirst().split(separator: "&") {
        guard let equals = pair.firstIndex(of: "=") else { continue }
        guard let value = pair[pair.index(after: equals)...].removingPercentEncoding else { throw .damaged }
        values[String(pair[..<equals])] = value
    }
    let version = values["v"]
    if let version, let number = Int(version), number < RemoteWire.version { throw .olderVersion }
    if let version, version != String(RemoteWire.version) { throw .newerVersion }
    let secret = values["s"] ?? ""
    let addresses = (values["a"] ?? "").split(separator: ",").map(String.init)
    guard version != nil,
          let publicKey = values["k"].flatMap(fromBase64Url), publicKey.count == keyLength,
          fromBase64Url(secret)?.count == 16,
          (1...maxAddresses).contains(addresses.count),
          addresses.allSatisfy(isAddress)
    else { throw .damaged }
    return PairingLink(publicKey: publicKey, secret: secret, addresses: addresses)
}

/// `host:port`, IPv6 in brackets. Nothing that could smuggle a path or user name into the URL.
public func isAddress(_ address: String) -> Bool {
    let pattern = #/(?:\[[0-9A-Fa-f:.]+(?:%[0-9A-Za-z_.\-]+)?\]|[0-9A-Za-z](?:[0-9A-Za-z.\-]*[0-9A-Za-z])?):([1-9][0-9]{0,4})/#
    guard let match = address.wholeMatch(of: pattern), let port = Int(match.output.1) else { return false }
    return port <= 65535
}

/// Whether the address is one that Tailscale gives out: 100.64.0.0/10 or fd7a:115c:a1e0::/48.
public func isTailscale(_ address: String) -> Bool {
    if address.hasPrefix("[") { return address.dropFirst().lowercased().hasPrefix("fd7a:115c:a1e0:") }
    guard let colon = address.lastIndex(of: ":") else { return false }
    let parts = address[..<colon].split(separator: ".", omittingEmptySubsequences: false).map { Int($0) }
    guard parts.count == 4, !parts.contains(nil), parts[0] == 100, let second = parts[1] else { return false }
    return (64...127).contains(second)
}
