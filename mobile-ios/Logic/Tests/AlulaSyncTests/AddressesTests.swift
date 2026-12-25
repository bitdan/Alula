import AlulaConnection
import AlulaProtocol
import AlulaTestSupport
import Testing

@testable import AlulaSync

/// What the scripts in protocol/behavior cannot say.
struct AddressesTests {
    private let written = KnownAddress(address: "10.0.0.9:27866", source: .user)

    @Test @LogicActor func readsWhatAnEarlierVersionSaved() throws {
        let storage = MemoryStorage()
        let id = toBase64Url(random(32))
        let saved = #"{"computers": [{"id": "\#(id)", "name": "PC", "addresses": ["192.168.1.5:27866", "[fd00::5]:27866"]}], "selected": "\#(id)"}"#
        storage.open(nil).write("computers", [UInt8](saved.utf8))
        let paired = PairedComputers(storage: storage, tools: AppTools(World()), platform: .ios, appVersion: "test")
        try paired.load()
        #expect(paired.state.computers.map(\.id) == [id])
        let expected = [KnownAddress(address: "192.168.1.5:27866"), KnownAddress(address: "[fd00::5]:27866")]
        #expect(paired.state.selected?.knownAddresses == expected)
    }

    @Test func readsBackWhatItWrote() throws {
        let addresses = [KnownAddress(address: "a:1", isProven: true), KnownAddress(address: "b:1"), written]
        #expect(decodeKnownAddresses(encodeAddresses(addresses)) == addresses)
        let later = try parseJson([UInt8](#"[{"address": "a:1", "source": "later"}]"#.utf8))
        #expect(decodeKnownAddresses(later) == [KnownAddress(address: "a:1")])
    }

    @Test func neverGivesUpWhatTheUserWrote() {
        let known = [KnownAddress(address: "a:1"), written]
        let many = (0..<8).map { "b\($0):1" }
        #expect(afterListing(known, reachedAt: "a:1", listed: many).map(\.address) == Array(many.prefix(6)) + ["a:1", written.address])
    }

    @Test func dropsWhatIsLeastLikelyToBeMissed() {
        let home = [KnownAddress(address: "a:1", isProven: true), KnownAddress(address: "b:1"), KnownAddress(address: "c:1")]
        let (proven, unproven, six) = ("100.64.0.1:1", "100.64.0.2:1", "[FD7A:115C:A1E0::1]:1")
        let away = [KnownAddress(address: proven, isProven: true), KnownAddress(address: unproven), KnownAddress(address: six)]
        func left(_ count: Int) -> [String] {
            let listed = (0..<count).map { "e\($0):1" }
            return afterListing(home + away, reachedAt: "e0:1", listed: listed).dropFirst(count).map(\.address)
        }
        #expect(left(3) == ["a:1", "b:1", proven, unproven, six])
        #expect(left(4) == ["a:1", proven, unproven, six])
        #expect(left(5) == [proven, unproven, six])
        #expect(left(6) == [proven, unproven])
        #expect(left(7) == [proven])
    }

    /// What an earlier version saved is not known to have worked.
    @Test func keepsWhatTheComputerDoesNotList() {
        var known = [KnownAddress(address: "192.168.1.5:1"), KnownAddress(address: "100.64.0.1:1")]
        for _ in 0..<5 { known = afterGreeting(known, reachedAt: "192.168.1.5:1", listed: ["192.168.1.5:1"]) }
        #expect(known.map(\.address) == ["192.168.1.5:1", "100.64.0.1:1"])
    }
}
