import AlulaProtocol

// Where a computer can be reached, and which addresses go when there are too many. The rules are in the
// protocol, under "地址的更新". The newest list comes first, so the oldest addresses are at the end.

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

    public var isTailscale: Bool { AlulaProtocol.isTailscale(address) }
}

/// The computer says where it is now, itself or with a pairing link. What it leaves out stays: it may not know
/// all of its addresses, such as one that a proxy app got from Tailscale.
func afterListing(_ known: [KnownAddress], reachedAt: String, listed: [String]) -> [KnownAddress] {
    var merged: [KnownAddress] = []
    for address in listed where !merged.contains(where: { $0.address == address }) {
        merged.append(known.first { $0.address == address } ?? KnownAddress(address: address))
    }
    merged += known.filter { !listed.contains($0.address) }
    while merged.count > maxAddresses {
        let removable = merged.reversed().filter { $0.address != reachedAt && $0.source == .computer }
        // The oldest come first here. Only a Tailscale address may work from outside.
        let older = removable.filter { !listed.contains($0.address) }
        let dropped = older.first { !$0.isTailscale && !$0.isProven } ?? older.first { !$0.isTailscale }
            ?? older.first { !$0.isProven } ?? older.first ?? removable.first
        guard let dropped else { break }
        merged.removeAll { $0.address == dropped.address }
    }
    return merged
}

/// A new connection. `listed` is nil when the computer does not say where it is.
func afterGreeting(_ known: [KnownAddress], reachedAt: String, listed: [String]?) -> [KnownAddress] {
    var proven = known
    for index in proven.indices where proven[index].address == reachedAt { proven[index].isProven = true }
    guard let listed else { return proven }
    return afterListing(proven, reachedAt: reachedAt, listed: listed)
}

func encodeAddresses(_ addresses: [KnownAddress]) -> JSONValue {
    .array(addresses.map { one in
        record([
            "address": .string(one.address),
            "source": .string(one.source.rawValue),
            "proven": .bool(one.isProven),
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
            isProven: saved["proven"].flag
        )
    }
}
