import AlulaProtocol

// Where a computer can be reached, and when an address is given up. The rules are in the protocol, under
// "地址的更新". The newest list comes first, so the oldest addresses are at the end.

public enum AddressSource: String, Sendable {
    /// From a pairing link, or from the computer itself.
    case computer
    /// Written by the user, so only the user takes it away. Nothing makes these yet.
    case user
}

public struct KnownAddress: Equatable, Sendable {
    public var address: String
    public var source = AddressSource.computer
    /// It has led to the computer at least once.
    public var isProven = false
    /// The computer has stopped listing it. That may be for a moment only.
    public var isMissing = false
}

/// A pairing link of a known computer was used. It says nothing about the addresses it leaves out.
func afterPairing(_ known: [KnownAddress], reachedAt: String, scanned: [String]) -> [KnownAddress] {
    merge(known, reachedAt: reachedAt, newest: scanned)
}

/// The computer says where it is now, in the middle of a connection. Nothing is given up for that alone.
func afterListing(_ known: [KnownAddress], reachedAt: String, listed: [String]) -> [KnownAddress] {
    let marked = known.map { one in
        var one = one
        one.isMissing = !listed.contains(one.address)
        return one
    }
    return merge(marked, reachedAt: reachedAt, newest: listed)
}

/// A new connection. `listed` is nil when the computer does not say where it is.
func afterGreeting(_ known: [KnownAddress], reachedAt: String, listed: [String]?) -> [KnownAddress] {
    var proven = known
    for index in proven.indices where proven[index].address == reachedAt { proven[index].isProven = true }
    guard let listed else { return proven }
    // Missing before this connection and still missing, while one that is listed works.
    if listed.contains(reachedAt) {
        proven.removeAll { $0.isMissing && !listed.contains($0.address) && $0.source == .computer }
    }
    return afterListing(proven, reachedAt: reachedAt, listed: listed)
}

private func merge(_ known: [KnownAddress], reachedAt: String, newest: [String]) -> [KnownAddress] {
    var merged: [KnownAddress] = []
    for address in newest where !merged.contains(where: { $0.address == address }) {
        var one = known.first { $0.address == address } ?? KnownAddress(address: address)
        one.isMissing = false
        merged.append(one)
    }
    merged += known.filter { !newest.contains($0.address) }
    while merged.count > maxAddresses {
        let removable = merged.filter { $0.address != reachedAt && $0.source == .computer }
        let older = removable.filter { !newest.contains($0.address) }
        guard let dropped = older.last(where: { !$0.isProven }) ?? older.last ?? removable.last else { break }
        merged.removeAll { $0.address == dropped.address }
    }
    return merged
}

func encodeAddresses(_ addresses: [KnownAddress]) -> JSONValue {
    .array(addresses.map { one in
        record([
            "address": .string(one.address),
            "source": .string(one.source.rawValue),
            "proven": .bool(one.isProven),
            "missing": .bool(one.isMissing),
        ])
    })
}

/// Earlier versions saved only the text of each.
func decodeKnownAddresses(_ value: JSONValue?) -> [KnownAddress] {
    value.list.map { one in
        if case .string(let address) = one { return KnownAddress(address: address) }
        let saved = JSONValue?(one).fields
        return KnownAddress(
            address: saved["address"].text,
            source: AddressSource(rawValue: saved["source"].text) ?? .computer,
            isProven: saved["proven"].flag,
            isMissing: saved["missing"].flag
        )
    }
}
