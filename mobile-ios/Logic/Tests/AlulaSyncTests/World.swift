import AlulaConnection
import AlulaProtocol
import AlulaTestSupport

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
    private var counter = 0
    private var tasks: [Task] = []

    let computerKeys = randomKeyPair()
    let strangerKeys = randomKeyPair()
    var hosts: [String: HostState] = [:]

    /// Those that got through the handshake with the real computer, the newest last.
    fileprivate(set) var connections: [Connection] = []
    fileprivate(set) var opened: [String] = []
    var onRequest: @LogicActor (Connection, JSONValue) -> Void = { _, _ in }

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
    private let app: AppTools
    private let events: any SocketEvents
    private var isOpen = true
    private var end = CloseReason.ended
    private var transport: Transport?
    private let joiner = MessageJoiner()

    init(_ world: World, _ address: String, _ app: AppTools, _ events: any SocketEvents) {
        self.world = world
        self.address = address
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
            if isOpen && host != .silent { receive(data) }
        }
    }

    private func receive(_ data: [UInt8]) {
        if let transport {
            if let message = try? joiner.add(transport.receiving.decrypt(data)) { world.onRequest(self, message) } else { cut() }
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

    private func deliver(_ data: [UInt8]) {
        world.soon { [self] in
            if isOpen && host != .silent { app.whenRunning { self.events.received(data) } }
        }
    }

    /// What was sent before still arrives.
    func cut(_ reason: CloseReason = .ended) {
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
        let address = String(url.dropFirst("ws://".count).dropLast("/v1".count))
        world.opened.append(address)
        let connection = Connection(world, address, self, events)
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
        1_798_000_000_000 + world.time
    }
}

/// Files that outlive the app, like those of a device.
@LogicActor
final class MemoryStorage: Storage {
    private let device = randomKeyPair()
    fileprivate(set) var stores: [String: [String: [UInt8]]] = [:]

    func loadDevice() -> KeyPair {
        device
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
        storage.stores[computer, default: [:]][name] = data
    }

    func remove(_ name: String) {
        storage.stores[computer]?[name] = nil
    }

    func destroy() {
        storage.stores[computer] = nil
    }
}
