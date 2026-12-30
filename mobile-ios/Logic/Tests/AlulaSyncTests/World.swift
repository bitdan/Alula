import AlulaConnection
import AlulaTestSupport

@testable import AlulaProtocol
@testable import AlulaSync

// Everything outside the logic, without a network, a disk or a clock. What is sent arrives at once, and
// time only moves when a test says so.

func random(_ length: Int) -> [UInt8] {
    (0..<length).map { _ in UInt8.random(in: 0...255) }
}

func randomKeyPair() -> KeyPair {
    guard let keys = try? KeyPair(privateKey: random(32)) else { preconditionFailure("32 bytes are a key") }
    return keys
}

enum HostState: String {
    case answering
    /// Turns every connection down at once.
    case refusing
    /// Nothing comes back, and nobody is told: a sleeping computer.
    case silent
    /// Something else at this address, with another key.
    case stranger
    /// Something else that knows no WebSocket.
    case web
    /// Takes the connection and ends it at once, like a proxy app whose way is barred.
    case dropping
    /// The same after some seconds, like a proxy app that got no answer.
    case givingUp = "giving_up"
}

@LogicActor
final class World {
    private struct Task {
        let at: Int64
        let number: Int
        let run: @LogicActor () -> Void
    }

    final class Timer: Cancellable {
        private let stop: @LogicActor () -> Void

        init(stop: @escaping @LogicActor () -> Void) {
            self.stop = stop
        }

        func cancel() {
            stop()
        }
    }

    private(set) var time: Int64 = 0
    var wallShift: Int64 = 0
    private var counter = 0
    private var tasks: [Task] = []

    let computerKeys = randomKeyPair()
    let strangerKeys = randomKeyPair()
    var hosts: [String: HostState] = [:]

    /// Those that got through the handshake with the real computer, the newest last.
    fileprivate(set) var connections: [Connection] = []
    fileprivate(set) var opened: [String] = []
    var onRequest: @LogicActor (Connection, JSONValue) -> Void = { _, _ in }
    /// The content of files, and how much of it has arrived.
    var onSegment: @LogicActor (Connection, FileSegment) -> Void = { _, _ in }

    fileprivate func next() -> Int {
        counter += 1
        return counter
    }

    fileprivate func soon(_ run: @escaping @LogicActor () -> Void) {
        _ = later(0, run)
    }

    fileprivate func later(_ delay: Int64, _ run: @escaping @LogicActor () -> Void) -> any Cancellable {
        let task = Task(at: time + delay, number: next(), run: run)
        tasks.append(task)
        return Timer { self.tasks.removeAll { $0.number == task.number } }
    }

    fileprivate func add(_ connection: Connection) {
        connections.append(connection)
    }

    fileprivate func remove(_ connection: Connection) {
        connections.removeAll { $0 === connection }
    }

    /// Runs what is due, and what that leads to, until `milliseconds` have passed.
    func pass(_ milliseconds: Int64 = 0) {
        let end = time + milliseconds
        while let index = tasks.indices.min(by: { (tasks[$0].at, tasks[$0].number) < (tasks[$1].at, tasks[$1].number) }), tasks[index].at <= end {
            let next = tasks.remove(at: index)
            time = max(time, next.at)
            next.run()
        }
        time = end
    }
}

@LogicActor
final class Connection: Socket {
    private let world: World
    private let address: String
    let isForFiles: Bool
    private let app: AppTools
    private let events: any SocketEvents
    private var isOpen = true
    /// The computer has hung up, and hears nothing more.
    private var isCut = false
    private var end = CloseReason.ended
    private var transport: Transport?
    private let joiner = MessageJoiner()

    init(_ world: World, _ address: String, isForFiles: Bool, _ app: AppTools, _ events: any SocketEvents) {
        self.world = world
        self.address = address
        self.isForFiles = isForFiles
        self.app = app
        self.events = events
    }

    private var host: HostState { world.hosts[address] ?? .silent }

    func open() {
        world.soon { [self] in
            switch host {
            case .refusing: cut(.refused)
            case .web: cut(.noWebSocket)
            case .dropping: cut()
            case .givingUp: _ = world.later(5000) { self.cut() }
            case .silent: break
            case .answering, .stranger: if isOpen { app.whenRunning { self.events.opened() } }
            }
        }
    }

    func send(_ data: [UInt8]) {
        world.soon { [self] in
            if isOpen && !isCut && host != .silent { receive(data) }
        }
    }

    private func receive(_ data: [UInt8]) {
        if let transport {
            guard let segment = try? transport.receiving.decrypt(data) else { return cut() }
            if isForFiles && joiner.isEmpty, let part = try? readFileSegment(segment) { return world.onSegment(self, part) }
            if let message = try? joiner.add(segment) { world.onRequest(self, message) } else { cut() }
            return
        }
        let keys = host == .stranger ? world.strangerKeys : world.computerKeys
        guard let responder = try? Responder(local: keys, ephemeral: randomKeyPair(), message: data) else { return cut() }
        transport = responder.transport
        world.add(self)
        deliver(responder.answer)
    }

    func send(_ message: JSONValue) throws {
        guard let transport else { preconditionFailure("Not connected") }
        for segment in try splitMessage(writeJson(message)) { deliver(try transport.sending.encrypt(segment)) }
    }

    func send(segment: [UInt8]) {
        guard let sealed = try? transport?.sending.encrypt(segment) else { preconditionFailure("Not connected") }
        deliver(sealed)
    }

    private func deliver(_ data: [UInt8]) {
        world.soon { [self] in
            if isOpen && host != .silent { app.whenRunning { self.events.received(data) } }
        }
    }

    /// What was sent before still arrives.
    func cut(_ reason: CloseReason = .ended) {
        isCut = true
        world.soon {
            if self.isOpen { self.end = reason }
            self.close()
        }
    }

    func close() {
        if !isOpen { return }
        isOpen = false
        world.remove(self)
        world.soon { self.app.whenRunning { self.events.closed(self.end) } }
    }
}

/// What one run of the app gets to see of the world.
@LogicActor
final class AppTools: ConnectionTools {
    private let world: World
    private var isRunning = true

    init(_ world: World) {
        self.world = world
    }

    func kill() {
        isRunning = false
        world.connections.forEach { $0.cut() }
    }

    func whenRunning(_ action: @LogicActor () -> Void) {
        if isRunning { action() }
    }

    func openSocket(_ url: String, _ events: any SocketEvents) -> any Socket {
        let isForFiles = url.hasSuffix("/v2/files")
        let address = String(url.dropFirst("ws://".count).dropLast((isForFiles ? "/v2/files" : "/v2").count))
        if !isForFiles { world.opened.append(address) }
        let connection = Connection(world, address, isForFiles: isForFiles, self, events)
        connection.open()
        return connection
    }

    func randomBytes(_ length: Int) -> [UInt8] {
        random(length)
    }

    func createId() -> String {
        "id-\(world.next())"
    }

    func after(_ delay: Int64, _ run: @escaping @LogicActor () -> Void) -> any Cancellable {
        world.later(delay) { self.whenRunning(run) }
    }

    func uptime() -> Int64 {
        world.time
    }

    func now() -> Int64 {
        1_798_000_000_000 + world.time + world.wallShift
    }
}

/// Files that outlive the app, like those of a device.
@LogicActor
final class MemoryStorage: Storage {
    private let device = randomKeyPair()
    var diskFull = false
    var stores: [String: [String: [UInt8]]] = [:]
    /// By computer.
    private(set) var fileStores: [String: MemoryFiles] = [:]

    func loadDevice() -> KeyPair {
        device
    }

    func files(_ computer: String) -> any FileStore {
        let files = fileStores[computer] ?? MemoryFiles()
        fileStores[computer] = files
        return files
    }

    func open(_ computer: String?) -> any Store {
        MemoryStore(self, computer ?? "")
    }
}

@LogicActor
private final class MemoryStore: Store {
    private let storage: MemoryStorage
    private let computer: String

    init(_ storage: MemoryStorage, _ computer: String) {
        self.storage = storage
        self.computer = computer
    }

    func read(_ name: String) -> [UInt8]? {
        storage.stores[computer]?[name]
    }

    func write(_ name: String, _ data: [UInt8]) {
        if !storage.diskFull { storage.stores[computer, default: [:]][name] = data }
    }

    func remove(_ name: String) {
        storage.stores[computer]?[name] = nil
    }

    func destroy() {
        storage.stores[computer] = nil
    }
}

func sumOf(_ data: [UInt8]) -> String {
    sha256(data).map { ($0 < 16 ? "0" : "") + String($0, radix: 16) }.joined()
}

struct Bytes: FileSource {
    let data: [UInt8]
}

/// What takes time on a device waits here until a test calls `settle`.
@LogicActor
final class MemoryFiles: FileStore {
    private var thumbnails: Set<String> = []

    func incomingPath(_ item: String) -> String { "part/\(item)" }

    func sentPreview(_ item: String) -> String? {
        thumbnails.contains(item) ? "preview/\(item).jpg" : nil
    }

    private(set) var copies: [String: [UInt8]] = [:]
    fileprivate(set) var parts: [String: [UInt8]] = [:]
    /// By place.
    private(set) var kept: [String: [UInt8]] = [:]
    private var waiting: [@LogicActor () -> Void] = []
    var space = Int64.max
    var canWrite = true

    func settle() {
        while !waiting.isEmpty { waiting.removeFirst()() }
    }

    func take(_ item: String, from source: any FileSource, most: Int64, name: String, onEnd: @escaping @LogicActor (Taken) -> Void) {
        waiting.append {
            guard let source = source as? Bytes else { preconditionFailure("Not made by a test") }
            if source.data.count > most { return onEnd(.lost(.tooLarge)) }
            if name.hasSuffix(".jpg") { self.thumbnails.insert(item) }
            self.copies[item] = source.data
            onEnd(.ready(size: Int64(source.data.count), sha256: sumOf(source.data)))
        }
    }

    func source(of text: String) -> any FileSource {
        Bytes(data: [UInt8](text.utf8))
    }

    func reader(_ item: String) -> (any FileReader)? {
        copies[item].map(MemoryReader.init)
    }

    func have(_ item: String) -> Int64 {
        Int64(parts[item]?.count ?? 0)
    }

    func writer(_ item: String) -> (any FileWriter)? {
        if !canWrite { return nil }
        parts[item] = parts[item] ?? []
        return MemoryWriter(self, item)
    }

    func hasSpace(_ item: String, size: Int64) -> Bool {
        size - have(item) <= space
    }

    func keep(_ item: String, name: String, sha256: String, onEnd: @escaping @LogicActor (Kept) -> Void) {
        waiting.append {
            let data = self.parts.removeValue(forKey: item) ?? []
            if sumOf(data) != sha256 { return onEnd(.lost(.mismatch)) }
            self.kept[name] = data
            onEnd(.at(place: name))
        }
    }

    func drop(_ item: String, keepPreview: Bool) {
        if !keepPreview { thumbnails.remove(item) }
        copies[item] = nil
        parts[item] = nil
    }

    func keepOnly(_ items: Set<String>, previews: Set<String>) {
        thumbnails.formIntersection(items.union(previews))
        copies = copies.filter { items.contains($0.key) }
        parts = parts.filter { items.contains($0.key) }
    }

    func destroy() {
        thumbnails = []
        copies = [:]
        parts = [:]
    }
}

@LogicActor
private final class MemoryReader: FileReader {
    private let data: [UInt8]

    init(_ data: [UInt8]) {
        self.data = data
    }

    func read(at: Int64, length: Int) -> [UInt8]? {
        Array(data[Int(at)..<(Int(at) + length)])
    }

    func close() {}
}

@LogicActor
private final class MemoryWriter: FileWriter {
    private let files: MemoryFiles
    private let item: String

    init(_ files: MemoryFiles, _ item: String) {
        self.files = files
        self.item = item
    }

    func append(_ data: [UInt8]) -> Bool {
        if files.canWrite { files.parts[item, default: []] += data }
        return files.canWrite
    }

    func close() {}
}
