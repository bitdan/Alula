import AlulaConnection
import AlulaProtocol
import AlulaTestSupport
import Testing

@testable import AlulaSync

private let home = "192.168.1.5:27866"
private let away = "100.64.0.1:27866"

@LogicActor
struct DiagnosisTests {
    @LogicActor
    private final class Requests {
        var ops: [String] = []
    }

    private let world = World()
    private let storage = MemoryStorage()
    private let requests = Requests()
    private var id: String { toBase64Url(world.computerKeys.publicKey) }

    private func load(_ addresses: [String]) throws -> PairedComputers {
        let known = addresses.map { "\"\($0)\"" }.joined(separator: ", ")
        let saved = #"{"computers": [{"id": "\#(id)", "name": "Secret PC", "addresses": [\#(known)]}], "selected": "\#(id)"}"#
        storage.open(nil).write("computers", [UInt8](saved.utf8))
        let data = try parseJson([UInt8](#"{"protocol": 1, "epoch": "one", "access": "operate", "computer": {"name": "PC"}, "sessions": []}"#.utf8))
        world.onRequest = { [requests] connection, request in
            let fields = JSONValue?(request).fields
            requests.ops.append(fields["op"].text)
            if fields["op"].text == "hello" {
                try? connection.send(.object(["t": .string("res"), "id": .string(fields["id"].text), "ok": .bool(true), "data": data]))
            }
        }
        let paired = PairedComputers(storage: storage, tools: AppTools(world), platform: .ios, appVersion: "test")
        try paired.load()
        return paired
    }

    private func known(_ paired: PairedComputers) -> [KnownAddress] {
        paired.state.computers.first?.knownAddresses ?? []
    }

    private func status(_ paired: PairedComputers) -> LinkStatus? {
        paired.state.computers.first?.computer.state.status
    }

    private func outcome(_ diagnosis: Diagnosis, _ address: String) -> ProbeOutcome? {
        diagnosis.state.checks[address]?.result?.outcome
    }

    @Test func tellsApartWhatHappens() throws {
        let hosts: [HostState] = [.refusing, .silent, .stranger, .web, .dropping, .givingUp]
        let addresses = hosts.indices.map { "10.0.0.\($0 + 1):27866" }
        for (address, host) in zip(addresses, hosts) { world.hosts[address] = host }
        let paired = try load(addresses)
        let diagnosis = Diagnosis(paired, id: id)
        diagnosis.start()
        world.pass(1000)
        // Those that take longer do not hold up the others.
        let soon: [ProbeOutcome?] = [.refused, nil, .stranger, .stranger, .dropped, nil]
        #expect(addresses.map { outcome(diagnosis, $0) } == soon)
        #expect(diagnosis.state.isChecking)
        world.pass(8000)
        // A proxy app that gave up after some seconds got no answer either.
        #expect(addresses.map { outcome(diagnosis, $0) } == soon.map { $0 ?? .silent })
        #expect(!diagnosis.state.isChecking)
        #expect(diagnosis.state.checks[addresses[5]]?.result?.took == 5000)
    }

    @Test func connectsAsSoonAsOneAddressWorks() throws {
        world.hosts[home] = .silent
        let paired = try load([home, away])
        // Long enough that the next try is far away.
        world.pass(60_000)
        #expect(status(paired) == .unreachable)
        world.hosts[away] = .answering
        let diagnosis = Diagnosis(paired, id: id)
        diagnosis.start()
        world.pass()
        #expect(outcome(diagnosis, away) == .works)
        #expect(status(paired) == .online)
        #expect(requests.ops == ["hello"])
    }

    @Test func checksAgainWhatCannotBeTrueAnyMore() throws {
        world.hosts[home] = .refusing
        let paired = try load([home])
        let diagnosis = Diagnosis(paired, id: id)
        diagnosis.start()
        world.pass(100)
        diagnosis.refresh()
        #expect(!diagnosis.state.isChecking)
        // The computer comes back by itself, and lists another address.
        world.hosts[home] = .answering
        world.pass(10_000)
        #expect(status(paired) == .online)
        #expect(outcome(diagnosis, home) == .refused)
        paired.changeAddresses(id) { $0 + [KnownAddress(address: away)] }
        diagnosis.refresh()
        world.pass(8000)
        #expect(outcome(diagnosis, home) == .works)
        #expect(outcome(diagnosis, away) == .silent)
        // Not while nobody looks.
        diagnosis.stop()
        paired.changeAddresses(id) { $0 + [KnownAddress(address: "10.0.0.1:1")] }
        diagnosis.refresh()
        #expect(!diagnosis.state.isChecking)
    }

    @Test func leavesTheConnectionAlone() throws {
        world.hosts[home] = .answering
        world.hosts[away] = .answering
        let paired = try load([home, away])
        world.pass()
        let connection = try #require(world.connections.first)
        let diagnosis = Diagnosis(paired, id: id)
        diagnosis.start()
        world.pass(1000)
        #expect(outcome(diagnosis, home) == .works)
        #expect(outcome(diagnosis, away) == .works)
        #expect(world.connections.count == 1 && world.connections.first === connection)
        // The computer has heard nothing of it: nothing was said after the handshake.
        #expect(requests.ops == ["hello"])
        #expect(status(paired) == .online)
    }

    @Test func doesNotPushOutAnotherDevice() throws {
        world.hosts[home] = .answering
        let paired = try load([home])
        world.pass()
        let bye = try parseJson([UInt8](#"{"t": "event", "event": "bye", "data": {"reason": "replaced"}}"#.utf8))
        try #require(world.connections.first).send(bye)
        world.pass()
        #expect(status(paired) == .replaced)
        let diagnosis = Diagnosis(paired, id: id)
        diagnosis.start()
        world.pass(1000)
        #expect(outcome(diagnosis, home) == .works)
        #expect(status(paired) == .replaced)
        #expect(requests.ops == ["hello"])
    }

    @Test func stopsWhenTheUserLeaves() throws {
        world.hosts[home] = .refusing
        let paired = try load([home, away])
        world.pass(60_000)
        let diagnosis = Diagnosis(paired, id: id)
        diagnosis.start()
        world.pass(100)
        diagnosis.stop()
        let opened = world.opened.count
        world.hosts[away] = .answering
        world.pass(100)
        // What was found out stays, and the rest is no longer waited for.
        #expect(Set(diagnosis.state.checks.keys) == [home])
        #expect(outcome(diagnosis, home) == .refused)
        #expect(world.opened.count == opened)
        #expect(requests.ops.isEmpty)
    }

    @Test func saysWhenThereIsNoNetwork() throws {
        let paired = try load([home, away])
        let diagnosis = Diagnosis(paired, id: id)
        diagnosis.start()
        world.pass(100)
        paired.setNetwork(false)
        world.pass(8000)
        #expect([home, away].allSatisfy { outcome(diagnosis, $0) == .noNetwork })
        let opened = world.opened.count
        diagnosis.start()
        world.pass()
        #expect([home, away].allSatisfy { outcome(diagnosis, $0) == .noNetwork })
        #expect(world.opened.count == opened)
    }

    @Test func addsWhatTheUserWrites() throws {
        world.hosts[away] = .answering
        let paired = try load([home])
        let diagnosis = Diagnosis(paired, id: id)
        diagnosis.start()
        #expect(diagnosis.add("my computer") == .invalid)
        #expect(diagnosis.add("100.64.0.1") == nil)
        world.pass(100)
        #expect(outcome(diagnosis, away) == .works)
        #expect(known(paired).map(\.address) == [home, away])
        #expect(known(paired).last?.source == .user)
        #expect(status(paired) == .online)
        // Still there after a restart.
        let saved = PairedComputers(storage: storage, tools: AppTools(World()), platform: .ios, appVersion: "test")
        try saved.load()
        #expect(known(saved) == known(paired))
        // The computer lists it as well later on.
        let listed = afterListing(known(paired), reachedAt: away, listed: [away, home])
        #expect(listed.map(\.address) == [away, home])
        #expect(listed.map(\.source) == [.user, .computer])
    }

    @Test func keepsAnAddressOnceWhenTheUserWritesItToo() throws {
        let paired = try load([home, away])
        #expect(Diagnosis(paired, id: id).add(home) == nil)
        #expect(known(paired).map(\.address) == [home, away])
        #expect(known(paired).map(\.source) == [.user, .computer])
    }

    @Test func givesUpNothingForANewOne() throws {
        let many = (1...8).map { "10.0.0.\($0):27866" }
        let paired = try load(many)
        let diagnosis = Diagnosis(paired, id: id)
        diagnosis.start()
        #expect(diagnosis.add(away) == .tooMany)
        #expect(known(paired).map(\.address) == many)
        #expect(diagnosis.add(many[3]) == nil)
        diagnosis.remove(many[0])
        #expect(diagnosis.add(away) == nil)
        let left = many.dropFirst() + [away]
        #expect(known(paired).map(\.address) == Array(left))
        #expect(Set(diagnosis.state.checks.keys) == Set(left))
    }

    @Test func keepsTheLastAddress() throws {
        let paired = try load([home, away])
        let diagnosis = Diagnosis(paired, id: id)
        diagnosis.start()
        diagnosis.remove(home)
        diagnosis.remove(away)
        #expect(known(paired).map(\.address) == [away])
        // What was removed while being checked does not come back.
        world.pass(10_000)
        #expect(Set(diagnosis.state.checks.keys) == [away])
    }

    @Test func readsAddresses() {
        func read(_ text: String) -> String? { readWrittenAddress(text, port: "27866") }
        #expect(read(" 192.168.1.5 ") == "192.168.1.5:27866")
        #expect(read("192。168。1。5：80") == "192.168.1.5:80")
        #expect(read("FD7A:115C:A1E0:0:0:0:0:1") == "[fd7a:115c:a1e0::1]:27866")
        #expect(read("[fd7a:115c:a1e0:0000::1]:9") == "[fd7a:115c:a1e0::1]:9")
        #expect(read("[::1]") == "[::1]:27866")
        #expect(read("fd00:0:0:0:1:0:0:1") == "[fd00::1:0:0:1]:27866")
        #expect(read("1:0:2:3:4:5:6:7") == "[1:0:2:3:4:5:6:7]:27866")
        let wrong = [
            "", "computer", "192.168.1", "192.168.1.256", "192.168.1.05", "192.168.1.5:", "192.168.1.5:0", "192.168.1.5:65536",
            "192.168.1.5/x", "user@192.168.1.5", "fd00::1::2", "fd00:1", "[fd00::1", "[fd00::1]80", "12345::1", "-1::1", "1:2:3:4:5:6:7:8:9", "::1%eth0",
        ]
        for text in wrong { #expect(read(text) == nil, "\(text)") }
    }

    @Test func sumsUp() {
        func sum(_ outcomes: [ProbeOutcome?], _ status: LinkStatus) -> Verdict {
            var state = DiagnosisState()
            for (index, one) in outcomes.enumerated() {
                state.checks["\(index):1"] = one.map { .done(ProbeResult(outcome: $0, took: 0)) } ?? .checking
            }
            return judge(state, status)
        }
        #expect(sum([.silent, nil], .unreachable) == .checking)
        #expect(sum([nil, .works], .connecting) == .works)
        #expect(sum([.works], .updateApp) == .turnedDown)
        #expect(sum([.silent, .silent], .online) == .connected)
        #expect(sum([.silent, .silent], .unreachable) == .silent)
        #expect(sum([.silent, .dropped, .refused], .unreachable) == .refused)
        #expect(sum([.stranger, .dropped, .silent], .unreachable) == .dropped)
        #expect(sum([.silent, .stranger], .unreachable) == .stranger)
        #expect(sum([.noNetwork, .silent], .noNetwork) == .noNetwork)
    }

    @Test func reportsNothingPrivate() throws {
        world.hosts[home] = .refusing
        let paired = try load([home, away])
        let diagnosis = Diagnosis(paired, id: id)
        diagnosis.start()
        #expect(diagnosis.add("fd00::1") == nil)
        world.pass(60_000)
        diagnosis.remove(away)
        paired.changeAddresses(id) { $0 + [KnownAddress(address: away)] }
        let current = try #require(status(paired))
        let text = report(known(paired), inUse: nil, status: current, state: diagnosis.state, appVersion: "1.2.3", system: "iOS 19")
        let expected = """
            Alula 1.2.3, iOS 19
            Connection: unreachable
            1. LAN IPv4 (port 27866): refused, 0 ms
            2. LAN IPv6 (port 27866, added by hand): silent, 8000 ms
            3. Tailscale IPv4 (port 27866): not checked
            """
        #expect(text == expected)
    }
}
