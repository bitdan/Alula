import AlulaConnection
import AlulaNotify
import struct Foundation.TimeZone
import Testing

@testable import AlulaProtocol
@testable import AlulaSync

private let host = "192.168.1.20:27866"

/// A computer that sends and takes files the way the protocol says, with the same tests as TransfersTest.kt.
@LogicActor
private final class Desk {
    final class Entry {
        let head: [String: JSONValue]
        let content: [UInt8]?
        let isIncoming: Bool
        var state: String
        var why: String?
        var have = 0

        init(_ head: [String: JSONValue], _ content: [UInt8]? = nil, isIncoming: Bool, state: String = "waiting", why: String? = nil) {
            self.head = head
            self.content = content
            self.isIncoming = isIncoming
            self.state = state
            self.why = why
        }
    }

    let world = World()
    private let storage = MemoryStorage()
    let id: String
    private var tools: AppTools
    private(set) var paired: PairedComputers
    private var chats: [Connection] = []

    /// Its list, the oldest first.
    private(set) var order: [String] = []
    private(set) var items: [String: Entry] = [:]
    var requests: [String] = []
    var downloadOffsets: [Int] = []
    var canTransfer: Bool
    var clock: Int64 = 1_798_000_000_000
    var sequences: [String: Int64] = [:]
    /// Refuses to take more.
    var isFull = false
    var ignoreFinish = false
    /// Hangs up once this many bytes of a file have gone one way or the other.
    var breaksAfter: Int?
    var refusesWith: String?
    var received: [String: [UInt8]] = [:]

    private var putting = ""
    /// Like the real one, it does not send more than the window without an answer.
    private var gives: [UInt8] = []
    private var given = 0
    private let window = 600_000

    init(canTransfer: Bool = true) throws {
        self.canTransfer = canTransfer
        id = toBase64Url(world.computerKeys.publicKey)
        tools = AppTools(world)
        paired = PairedComputers(storage: storage, tools: tools, platform: .ios, appVersion: "0.2.0")
        world.hosts[host] = .answering
        world.onRequest = { [unowned self] in answer($0, JSONValue?($1).fields) }
        world.onSegment = { [unowned self] in take($0, $1) }
        let seed = #"{"computers":[{"id":"\#(id)","name":"PC","addresses":["\#(host)"]}],"selected":"\#(id)"}"#
        storage.stores[""] = ["computers": [UInt8](seed.utf8)]
        try paired.load()
        world.pass()
    }

    var computer: Computer {
        guard let paired = paired.state.computers.first else { preconditionFailure("Not paired") }
        return paired.computer
    }

    var transfers: Transfers { computer.transfers }
    var records: [TransferRecord] { transfers.state.records }

    var files: MemoryFiles {
        guard let files = storage.fileStores[id] else { preconditionFailure("Not loaded") }
        return files
    }

    func restartApp() throws {
        tools.kill()
        chats = []
        world.pass()
        tools = AppTools(world)
        paired = PairedComputers(storage: storage, tools: tools, platform: .ios, appVersion: "0.2.0")
        try paired.load()
        world.pass()
    }

    func goOffline() {
        world.hosts[host] = .refusing
        world.connections.forEach { $0.cut() }
        chats = []
        world.pass()
    }

    func comeBack() {
        world.hosts[host] = .answering
        computer.retryNow()
        world.pass()
    }

    /// Lets what takes time on the device happen, too.
    func settle(_ milliseconds: Int64 = 0) {
        for _ in 0..<4 {
            files.settle()
            world.pass(milliseconds)
        }
    }

    func state(_ id: String) -> TransferState? {
        records.first { $0.id == id }?.state
    }

    func forgetAll() {
        order = []
        items = [:]
        received = [:]
    }

    // MARK: The computer

    func offerText(_ id: String, _ text: String, state: String = "waiting") {
        add(id, Entry(["text": .string(text)], isIncoming: false, state: state))
    }

    func offerFile(_ id: String, _ name: String, _ data: [UInt8], sum: String? = nil) {
        add(id, Entry(file(name, data.count, sum ?? sumOf(data)), data, isIncoming: false))
    }

    private func file(_ name: String, _ size: Int, _ sum: String) -> [String: JSONValue] {
        ["name": .string(name), "size": .number(Double(size)), "sha256": .string(sum)]
    }

    private func add(_ id: String, _ entry: Entry) {
        order.append(id)
        items[id] = entry
        tellAll(id)
        world.pass()
    }

    func end(_ id: String, _ state: String) {
        items[id]?.state = state
        tellAll(id)
        world.pass()
    }

    private func describe(_ id: String) -> JSONValue {
        guard let entry = items[id] else { return .null }
        let (from, to) = entry.isIncoming ? ("me", "computer") : ("computer", "me")
        var fields = entry.head
        fields["item"] = .string(id)
        fields["from"] = .object(["kind": .string(from)])
        fields["to"] = .object(["kind": .string(to)])
        fields["at"] = .number(Double(clock))
        fields["seq"] = .number(Double(sequences[id] ?? Int64(order.firstIndex(of: id)! + 1)))
        fields["have"] = .number(Double(entry.have))
        fields["state"] = .string(entry.state)
        fields["why"] = entry.why.map(JSONValue.string)
        return .object(fields)
    }

    private func tell(_ connection: Connection, _ id: String) {
        try? connection.send(.object([
            "t": .string("event"), "event": .string("transfers"), "data": .object(["items": .array([describe(id)])]),
        ]))
    }

    private func tellAll(_ id: String) {
        chats.forEach { tell($0, id) }
    }

    private func answer(_ from: Connection, _ request: [String: JSONValue]) {
        let op = request["op"].text
        let args = request["args"].fields
        let item = args["item"].text
        if op != "ping" { requests.append(item.isEmpty ? op : "\(op) \(item)") }
        func reply(_ data: [String: JSONValue]) {
            try? from.send(.object(["t": .string("res"), "id": .string(request["id"].text), "ok": .bool(true), "data": .object(data)]))
        }
        func refuse(_ code: String) {
            let error = JSONValue.object(["code": .string(code), "message": .string("")])
            try? from.send(.object(["t": .string("res"), "id": .string(request["id"].text), "ok": .bool(false), "error": error]))
        }
        func replyItem() {
            if items[item] == nil { refuse("not_found") } else { reply(["item": describe(item)]) }
        }
        switch op {
        case "ping":
            reply([:])
        case "hello":
            #expect(args["transfer"].flag)
            chats.append(from)
            var hello: [String: JSONValue] = [
                "protocol": .number(3), "epoch": .string("e"), "access": .string("read"), "computer": .object(["name": .string("PC")]),
                "sessions": .array([]),
            ]
            if canTransfer { hello["transfer"] = .object(["bytes": .number(1_000_000), "text": .number(20), "window": .number(Double(window))]) }
            reply(hello)
            if canTransfer { order.filter { items[$0]?.state == "waiting" }.forEach { tell(from, $0) } }
        case "transfer.list":
            var all = Array(order.reversed())
            if let before = args["before"].textOrNil, let index = all.firstIndex(of: before) { all = Array(all[(index + 1)...]) }
            reply(["items": .array(all.prefix(2).map(describe)), "more": .bool(all.count > 2)])
        case "transfer.text":
            if items[item] == nil {
                order.append(item)
                items[item] = Entry(["text": .string(args["text"].text)], isIncoming: true, state: "done")
            }
            replyItem()
        case "transfer.offer":
            if isFull { return refuse("not_possible") }
            if items[item] == nil {
                let size = Int(args["size"].count)
                let head = file(args["name"].text, size, args["sha256"].text)
                let content = [UInt8](repeating: 0, count: size)
                order.append(item)
                items[item] = Entry(head, content, isIncoming: true, state: refusesWith == nil ? "waiting" : "failed", why: refusesWith)
            }
            // The event may well be faster than the answer.
            tellAll(item)
            replyItem()
        case "transfer.cancel", "transfer.finish":
            if ignoreFinish && op == "transfer.finish" { return }
            if let entry = items[item], entry.state == "waiting" {
                entry.why = args["why"].textOrNil
                entry.state = op == "transfer.cancel" ? "cancelled" : entry.why == nil ? "done" : "failed"
            }
            replyItem()
        case "transfer.put", "transfer.get":
            guard let entry = items[item], let content = entry.content else { return refuse("not_found") }
            if entry.state != "waiting" { return refuse("already_handled") }
            if op == "transfer.put" {
                putting = item
                reply(["have": .number(Double(entry.have))])
                if content.isEmpty { landed(from, item) }
            } else {
                let at = Int(args["at"].count)
                downloadOffsets.append(at)
                reply(["have": .number(Double(at))])
                give(from, content, at, told: at)
            }
        default:
            refuse("unknown_op")
        }
    }

    private func give(_ to: Connection, _ content: [UInt8], _ at: Int, told: Int) {
        gives = content
        given = at
        while given < content.count && given - told < window {
            if let limit = breaksAfter, given >= limit {
                breaksAfter = nil
                return to.cut()
            }
            let end = min(given + 30_000, content.count)
            to.send(segment: writeContent(Array(content[given..<end])))
            given = end
        }
    }

    private func take(_ from: Connection, _ segment: FileSegment) {
        switch segment {
        case .have(let count):
            give(from, gives, given, told: Int(count))
        case .content(let data):
            guard let entry = items[putting] else { return }
            received[putting, default: []] += data
            entry.have = received[putting]?.count ?? 0
            if let limit = breaksAfter, entry.have >= limit {
                breaksAfter = nil
                return from.cut()
            }
            from.send(segment: writeHave(Int64(entry.have)))
            if entry.have == entry.content?.count { landed(from, putting) }
        }
    }

    private func landed(_ from: Connection, _ item: String) {
        items[item]?.state = "done"
        tell(from, item)
        tellAll(item)
    }
}

private func bytes(_ text: String) -> [UInt8] {
    [UInt8](text.utf8)
}

private func name(of record: TransferRecord?) -> String? {
    if case .file(let name, _, _) = record?.item.content { name } else { nil }
}

@LogicActor
private final class ReceivedNotices: NoticeSink {
    var told: [ReceivedNotice] = []
    var isShown = false

    func show(_ notice: SessionNotice) {}

    func withdraw(_ place: SessionPlace) {}

    func show(_ notice: ReceivedNotice) {
        told.append(notice)
        isShown = true
    }

    func withdrawReceived(_ computer: String) {
        isShown = false
    }
}

@LogicActor
struct TransfersTests {
    @Test func localFifoSurvivesRollbackRestartAndOutOfOrderAcknowledgements() throws {
        let desk = try Desk()
        desk.goOffline()
        desk.transfers.sendText("first", fileName: "x.txt")
        desk.world.wallShift -= 60_000
        desk.transfers.sendText("second", fileName: "x.txt")
        desk.transfers.sendText("third", fileName: "x.txt")
        try desk.restartApp()
        #expect(desk.records.map(\.item.content) == [.text("first"), .text("second"), .text("third")])
        try #require(desk.records.count == 3)
        let ids = desk.records.map(\.id)
        var second = desk.records[1].item
        second.seq = 3
        second.state = .done
        desk.transfers.received([second])
        #expect(desk.records.map(\.id) == [ids[1], ids[0], ids[2]])

        desk.sequences[ids[0]] = 1
        desk.sequences[ids[2]] = 5
        desk.comeBack()
        #expect(desk.records.map(\.item.seq) == [1, 3, 5])
        #expect(desk.records.allSatisfy { $0.isKnown && $0.state == .done })
        desk.goOffline()
        try desk.restartApp()
        #expect(desk.records.map(\.id) == ids)
        #expect(desk.records.map(\.item.seq) == [1, 3, 5])
    }

    @Test func ignoresMissingSequencesAndOrdersReplays() throws {
        let desk = try Desk()
        desk.goOffline()
        desk.transfers.sendText("text", fileName: "x.txt")
        var base = try #require(desk.records.first?.item)
        base.state = .done
        var invalid = base
        invalid.id = "invalid"
        var earlier = base
        earlier.id = "z"
        earlier.seq = 7
        base.seq = 8
        desk.transfers.received([invalid, base, earlier, earlier])
        #expect(desk.records.map(\.id) == ["z", base.id])
        #expect(desk.records.map(\.item.seq) == [7, 8])
    }

    @Test func retriesOnlyTheReceiptAfterRestartAndReplays() throws {
        let desk = try Desk()
        desk.ignoreFinish = true
        desk.offerText("c1", "received")
        desk.end("c1", "waiting")
        #expect(desk.requests.count { $0 == "transfer.finish c1" } == 1)
        desk.goOffline()
        try desk.restartApp()
        #expect(desk.records.count == 1)
        #expect(desk.state("c1") == .done)
        desk.ignoreFinish = false
        desk.comeBack()
        #expect(desk.items["c1"]?.state == "done")

        desk.end("c1", "waiting")
        #expect(desk.items["c1"]?.state == "done")
        #expect(desk.records.filter(\.isReceived).count == 1)
        #expect(!desk.requests.contains("transfer.cancel c1"))
    }

    @Test func staleEventsDoNotCancelSentText() throws {
        let desk = try Desk()
        desk.transfers.sendText("sent", fileName: "x.txt")
        desk.world.pass()
        let id = try #require(desk.records.first?.id)
        desk.end(id, "waiting")
        #expect(desk.state(id) == .done)
        #expect(!desk.requests.contains("transfer.cancel \(id)"))
        #expect(!desk.requests.contains("transfer.finish \(id)"))
    }

    @Test func tellsOnceWhatArrivedUntilItIsSeen() throws {
        let desk = try Desk()
        let sink = ReceivedNotices()
        let notifier = Notifier(paired: desk.paired, sink: sink)
        desk.paired.watcher = notifier
        desk.offerText("a", "seen in the list")
        notifier.setInView(.nothing)
        #expect(sink.told.isEmpty)
        desk.offerText("b", "one") // Same millisecond as a.
        desk.clock -= 60_000
        desk.offerText("c", "two")
        // The list was in front when the first one came, but the chat with the computer was not.
        #expect(sink.told.map(\.count) == [2, 3])
        #expect(sink.told.last?.latest == .text("two"))
        notifier.setInView(.chat(computer: desk.id))
        #expect(!sink.isShown)
        desk.paired.markReceivedSeen(desk.id)
        notifier.setInView(.nothing)
        desk.paired.changeSettings { $0.notifiesReceived = false }
        desk.offerText("d", "quiet")
        desk.paired.changeSettings { $0.notifiesReceived = true }
        desk.offerText("e", "loud")
        #expect(sink.told.map(\.count) == [2, 3, 2])
        #expect(sink.told.last?.latest == .text("loud"))
        desk.end("e", "waiting")
        #expect(sink.told.count == 3)

        desk.goOffline()
        try desk.restartApp()
        let seen = try #require(desk.paired.state.seenReceived[desk.id])
        #expect(desk.records.filter { $0.isReceived && $0.receivedOrder > seen }.count == 2)
        desk.paired.markReceivedSeen(desk.id)
        #expect(desk.paired.state.seenReceived[desk.id] == desk.records.map(\.receivedOrder).max())
    }

    @Test func textGoesBothWaysAndIsKeptWhileOffline() throws {
        let desk = try Desk()
        desk.transfers.sendText("会议室改到 302", fileName: "x.txt")
        desk.world.pass()
        let sent = try #require(desk.records.first)
        #expect(sent.state == .done)
        #expect(desk.items[sent.id]?.state == "done")

        desk.offerText("c1", "收到")
        #expect(desk.state("c1") == .done)
        #expect(desk.items["c1"]?.state == "done")

        desk.goOffline()
        desk.transfers.sendText("晚点到", fileName: "x.txt")
        let waiting = try #require(desk.records.last)
        #expect(waiting.state == .waiting)
        // Closing the app loses nothing.
        try desk.restartApp()
        #expect(desk.state(waiting.id) == .waiting)
        desk.comeBack()
        #expect(desk.state(waiting.id) == .done)
        #expect(desk.items.count == 3)
    }

    @Test func aFileIsCopiedSentAndTheCopyDeleted() throws {
        let desk = try Desk()
        let data = random(700_000)
        desk.transfers.sendFile("照片/IMG 1.jpg", from: Bytes(data: data), size: Int64(data.count))
        #expect(desk.records.first?.isPreparing == true)
        desk.world.pass()
        #expect(desk.items.isEmpty, "Not before its sum is known")
        desk.settle()
        let record = try #require(desk.records.first)
        #expect(record.state == .done)
        #expect(name(of: record) == "IMG 1.jpg")
        #expect(desk.received[record.id] == data)
        #expect(desk.files.copies.isEmpty)
        #expect(!desk.transfers.state.isMoving)
        #expect(record.place == nil)
        #expect(record.sentPreview == "preview/\(record.id).jpg")
        desk.settle(1000)
        try desk.restartApp()
        #expect(desk.records.first?.sentPreview == record.sentPreview)
    }

    @Test func cancellingDuringCopyRemovesThePreview() throws {
        let desk = try Desk()
        desk.transfers.sendFile("a.jpg", from: Bytes(data: random(100)), size: nil)
        let id = try #require(desk.records.first).id
        desk.transfers.cancel(id)
        desk.settle()
        #expect(desk.files.sentPreview(id) == nil)
        #expect(desk.records.first?.sentPreview == nil)
        #expect(desk.files.copies.isEmpty)
    }

    @Test func previewsWhileMovingNeverBecomeAvailableFiles() throws {
        let desk = try Desk()
        let data = random(900_000)
        desk.breaksAfter = 300_000
        desk.transfers.sendFile("a.jpg", from: Bytes(data: data), size: nil)
        desk.settle()
        let outgoing = try #require(desk.records.first)
        #expect(outgoing.state == .waiting)
        #expect(outgoing.sentPreview == "preview/\(outgoing.id).jpg")
        desk.transfers.cancel(outgoing.id)
        desk.settle()
        #expect(desk.records.first?.sentPreview == nil)

        desk.breaksAfter = 300_000
        desk.offerFile("photo", "b.JPEG", data)
        var incoming = try #require(desk.records.first { $0.id == "photo" })
        #expect(incoming.place == nil)
        #expect(incoming.partialPhoto?.path == "part/photo")
        incoming.item.have = 61_000
        #expect(incoming.partialPhoto?.count == 32_768)
        incoming.item.have = Int64.max
        #expect(incoming.partialPhoto?.count == 524_288)
        incoming.item.content = .file(name: "large.jpg", size: 5_000_000, sha256: "")
        #expect(incoming.partialPhoto?.count == 2_097_152)
        incoming.item.have = 100
        #expect(incoming.partialPhoto == nil)
        desk.settle(1000)
        let complete = try #require(desk.records.first { $0.id == "photo" })
        #expect(complete.partialPhoto == nil)
        #expect(complete.place == "b.JPEG")
        #expect(desk.files.kept["b.JPEG"] == data)
    }

    @Test func reconnectAcrossTimeZonesKeepsTheDownloadAndItsTimestamp() throws {
        let desk = try Desk()
        let data = random(900_000)
        desk.clock = 1_767_283_200_000
        desk.breaksAfter = 300_000
        desk.offerFile("c1", "report.bin", data)
        desk.goOffline()
        let offset = try #require(desk.files.parts["c1"]?.count)
        #expect((1..<data.count).contains(offset))
        let at = try #require(desk.records.first).item.at
        let shanghai = try #require(TimeZone(identifier: "Asia/Shanghai"))
        #expect(transferDivider(at, nil, zone: shanghai) == "2026-01-02")
        #expect(transferClock(at, zone: shanghai) == "00:00")

        desk.comeBack()
        desk.settle(1000)
        #expect(desk.records.count == 1)
        let record = try #require(desk.records.first)
        #expect(record.id == "c1")
        #expect(record.state == .done)
        #expect(record.item.at == at)
        let utc = try #require(TimeZone(identifier: "UTC"))
        #expect(transferDivider(record.item.at, nil, zone: utc) == "2026-01-01")
        #expect(transferClock(record.item.at, zone: utc) == "16:00")
        #expect(desk.downloadOffsets == [0, offset])
        #expect(desk.files.kept["report.bin"] == data)
    }

    @Test func filesGoOnWhereTheyStopped() throws {
        let desk = try Desk()
        let data = random(900_000)
        desk.breaksAfter = 300_000
        desk.transfers.sendFile("a.bin", from: Bytes(data: data), size: nil)
        desk.settle()
        let id = try #require(desk.records.first).id
        #expect(desk.state(id) == .waiting)
        #expect((300_000..<data.count).contains(desk.received[id]?.count ?? 0))
        desk.settle(1000)
        #expect(desk.state(id) == .done)
        #expect(desk.received[id] == data)

        desk.breaksAfter = 300_000
        desk.offerFile("c1", "b.bin", data)
        #expect((1..<data.count).contains(desk.files.parts["c1"]?.count ?? 0))
        // The rest comes in another run of the app.
        try desk.restartApp()
        desk.settle(1000)
        #expect(desk.files.kept["b.bin"] == data)
        #expect(desk.items["c1"]?.state == "done")
        #expect(desk.state("c1") == .done)
        #expect(desk.records.first { $0.id == "c1" }?.place == "b.bin")
    }

    @Test func whatArrivedIsNotFetchedAgainWhenTheComputerDidNotHearOfIt() throws {
        let desk = try Desk()
        desk.offerFile("c1", "../../a:b.txt", bytes("hello"))
        desk.goOffline()
        desk.files.settle()
        #expect(desk.records.first?.place == "a_b.txt")
        #expect(desk.state("c1") == .done)
        desk.requests = []
        desk.comeBack()
        #expect(desk.items["c1"]?.state == "done")
        #expect(!desk.requests.contains { $0.hasPrefix("transfer.get") })
    }

    @Test func whatCannotBeTakenIsRefusedWithAReason() throws {
        let desk = try Desk()
        desk.offerFile("c1", "a.txt", bytes("hello"), sum: String(repeating: "0", count: 64))
        desk.settle()
        #expect(desk.items["c1"]?.why == "mismatch")
        #expect(desk.records.last?.item.loss == .mismatch)
        #expect(desk.files.kept.isEmpty)

        desk.files.space = 3
        desk.offerFile("c2", "b.txt", bytes("hello"))
        #expect(desk.items["c2"]?.why == "no_space")
        desk.files.space = 100
        desk.files.canWrite = false
        desk.offerFile("c3", "c.txt", bytes("hello"))
        #expect(desk.items["c3"]?.why == "unwritable")
        #expect(desk.state("c3") == .failed)
    }

    @Test func theComputerMayRefuseToo() throws {
        let desk = try Desk()
        desk.refusesWith = "no_folder"
        desk.transfers.sendFile("a.txt", from: Bytes(data: bytes("a")), size: 1)
        desk.settle()
        #expect(desk.records.last?.item.loss == .noFolder)
        #expect(desk.records.last?.isKnown == true, "It was the computer")
        #expect(desk.files.copies.isEmpty)

        desk.transfers.sendFile("big.iso", from: Bytes(data: []), size: 1_000_001)
        #expect(desk.records.last?.item.loss == .tooLarge)
        // Nobody knew the size before.
        desk.transfers.sendFile("big.iso", from: Bytes(data: [UInt8](repeating: 0, count: 1_000_001)), size: nil)
        desk.settle()
        #expect(desk.records.last?.item.loss == .tooLarge)
    }

    @Test func aFullListWaitsForItsTurn() throws {
        let desk = try Desk()
        desk.offerText("c1", "received")
        desk.isFull = true
        desk.transfers.sendFile("a.txt", from: Bytes(data: bytes("a")), size: 1)
        desk.settle()
        // Replaying an old receipt does not free another slot.
        desk.end("c1", "done")
        #expect(desk.records.last?.state == .waiting)
        #expect(desk.requests.count { $0.hasPrefix("transfer.offer") } == 1)
        desk.isFull = false
        desk.goOffline()
        desk.comeBack()
        desk.settle()
        #expect(desk.records.last?.state == .done)
    }

    @Test func cancellingIsHeardOnBothSides() throws {
        let desk = try Desk()
        desk.breaksAfter = 100_000
        desk.transfers.sendFile("a.bin", from: Bytes(data: random(500_000)), size: nil)
        desk.settle()
        let id = try #require(desk.records.first).id
        desk.transfers.cancel(id)
        desk.world.pass(60_000)
        #expect(desk.items[id]?.state == "cancelled")
        #expect(desk.state(id) == .cancelled)
        #expect(desk.files.copies.isEmpty)

        // Nobody could hear it at the time.
        desk.breaksAfter = 100_000
        desk.offerFile("c1", "b.bin", random(500_000))
        desk.goOffline()
        desk.transfers.cancel("c1")
        #expect(desk.files.parts.isEmpty)
        desk.comeBack()
        #expect(desk.items["c1"]?.state == "cancelled")

        // On the computer, in the middle of it.
        desk.breaksAfter = 100_000
        desk.offerFile("c2", "c.bin", random(500_000))
        desk.end("c2", "cancelled")
        #expect(desk.state("c2") == .cancelled)
        #expect(desk.files.parts.isEmpty)
    }

    @Test func hearsWhatEndedWhileItWasAway() throws {
        let desk = try Desk()
        desk.breaksAfter = 100_000
        desk.offerFile("c1", "a.bin", random(500_000))
        desk.goOffline()
        desk.items["c1"]?.state = "expired"
        desk.sequences["c1"] = 1
        for index in 1...5 {
            let id = "t\(6 - index)"
            desk.sequences[id] = Int64(index + 1)
            desk.offerText(id, "\(index)", state: "done")
        }
        desk.comeBack()
        #expect(desk.state("c1") == .expired)
        #expect(desk.records.map(\.id) == ["c1", "t5", "t4", "t3", "t2", "t1"])

        // One that the computer has forgotten is sent again.
        desk.breaksAfter = 100_000
        desk.transfers.sendFile("b.bin", from: Bytes(data: random(300_000)), size: nil)
        desk.settle()
        let id = try #require(desk.records.last { !$0.item.isIncoming }).id
        desk.goOffline()
        desk.forgetAll()
        desk.comeBack()
        desk.settle(2000)
        #expect(desk.items[id]?.state == "done")
    }

    @Test func givesUpAfterAWeek() throws {
        let desk = try Desk()
        desk.goOffline()
        desk.transfers.sendFile("a.txt", from: Bytes(data: bytes("a")), size: 1)
        desk.files.settle()
        desk.world.pass(7 * 24 * 60 * 60 * 1000)
        try desk.restartApp()
        #expect(desk.records.first?.state == .expired)
        #expect(desk.files.copies.isEmpty)
    }

    @Test func noRequestsWithoutTransferCapability() throws {
        let desk = try Desk(canTransfer: false)
        #expect(desk.transfers.state.isTransferDisabled)
        desk.transfers.sendText("留着", fileName: "x.txt")
        desk.world.pass()
        #expect(desk.requests == ["hello"])
        #expect(desk.records.first?.state == .waiting)
        // After an update there.
        desk.canTransfer = true
        desk.goOffline()
        #expect(!desk.transfers.state.isTransferDisabled)
        desk.comeBack()
        #expect(desk.records.first?.state == .done)
    }

    @Test func longTextBecomesAFileAndEmptyFilesWork() throws {
        let desk = try Desk()
        desk.transfers.sendText("一二三四五六七八", fileName: "文字.txt")
        desk.settle()
        let record = try #require(desk.records.first)
        #expect(name(of: record) == "文字.txt")
        #expect(desk.received[record.id] == bytes("一二三四五六七八"))
        desk.transfers.sendFile("空的", from: Bytes(data: []), size: 0)
        desk.settle()
        #expect(desk.records.last?.state == .done)
        desk.offerFile("c1", "empty", [])
        desk.settle()
        #expect(desk.files.kept["empty"] == [])
        #expect(desk.items["c1"]?.why == nil)
        #expect(desk.items["c1"]?.state == "done")
    }

    @Test func manyFilesShareAConnectionAndForgettingDeletesThem() throws {
        let desk = try Desk()
        for index in 0..<3 { desk.offerFile("c\(index)", "\(index).txt", [UInt8(index)]) }
        for _ in 0..<6 { desk.settle() }
        #expect(desk.files.kept.count == 3)
        #expect(desk.world.connections.count == 2, "One for conversations, one for files")
        desk.world.pass(60_000)
        #expect(desk.world.connections.count == 1, "It is closed when idle")
        desk.offerFile("c9", "x.bin", random(10))
        let files = desk.files
        desk.paired.forget(desk.id)
        files.settle()
        #expect(files.parts.isEmpty && files.copies.isEmpty)
    }

    @Test(arguments: [
        ("报价.pdf", "报价.pdf"), ("../../etc/passwd", "passwd"), (#"C:\Users\a\b.txt"#, "b.txt"), ("a/b/", "b"), ("..", "file"), ("", "file"),
        (" . ", "file"), (".hidden", "hidden"), ("a:b*c?.txt", "a_b_c_.txt"), ("photo\u{202E}gpj.exe", "photogpj.exe"),
        ("line\nbreak\u{0}.txt", "linebreak.txt"), ("trailing. . ", "trailing"),
    ])
    func namesFromElsewhereStayInTheirFolder(given: String, expected: String) {
        #expect(safeFileName(given) == expected)
    }

    @Test func longNamesAreShortened() {
        let long = safeFileName(String(repeating: "长", count: 200) + ".pdf")
        #expect(long.hasSuffix("长.pdf") && long.utf8.count <= 200)
        #expect(safeFileName(String(repeating: "😀", count: 100)).utf8.count <= 200)
    }
}
