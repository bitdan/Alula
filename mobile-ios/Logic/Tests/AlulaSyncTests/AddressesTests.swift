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
        let addresses = [KnownAddress(address: "a:1", isProven: true), KnownAddress(address: "b:1", isMissing: true), written]
        #expect(decodeKnownAddresses(encodeAddresses(addresses)) == addresses)
        let later = try parseJson([UInt8](#"[{"address": "a:1", "source": "later"}]"#.utf8))
        #expect(decodeKnownAddresses(later) == [KnownAddress(address: "a:1")])
    }

    @Test func neverGivesUpWhatTheUserWrote() {
        var missing = written
        missing.isMissing = true
        let known = [KnownAddress(address: "a:1"), missing]
        #expect(afterGreeting(known, reachedAt: "a:1", listed: ["a:1"]).last?.address == written.address)
        let many = (0..<8).map { "b\($0):1" }
        #expect(afterListing(known, reachedAt: "a:1", listed: many).map(\.address) == Array(many.prefix(6)) + ["a:1", written.address])
    }

    @Test func dropsTheOldestUnprovenFirst() {
        let known = [
            KnownAddress(address: "a:1"), KnownAddress(address: "b:1"),
            KnownAddress(address: "c:1", isProven: true), KnownAddress(address: "d:1", isProven: true),
        ]
        let listed = (0..<5).map { "e\($0):1" }
        #expect(afterListing(known, reachedAt: "e0:1", listed: listed).map(\.address) == listed + ["a:1", "c:1", "d:1"])
        let more = (0..<7).map { "e\($0):1" }
        #expect(afterListing(known, reachedAt: "e0:1", listed: more).map(\.address) == more + ["c:1"])
    }
}
