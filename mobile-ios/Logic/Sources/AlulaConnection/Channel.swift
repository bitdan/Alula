import AlulaProtocol

/// Covers opening the socket and the handshake. The computer gives up after 10 seconds.
private let handshakeTimeout: Int64 = 8000

@LogicActor
struct ChannelEvents {
    /// Any data at all, before it is known to be a whole message.
    var active: @LogicActor () -> Void = {}
    var received: @LogicActor (ComputerMessage) -> Void
    /// Only on a connection for files.
    var receivedSegment: @LogicActor (FileSegment) -> Void = { _ in }
    var closed: @LogicActor () -> Void
}

/// One encrypted connection. Once closed it stays closed.
@LogicActor
public final class Channel {
    /// The one it was opened with.
    public let address: String
    private let socket: any Socket
    private let transport: Transport
    private let isForFiles: Bool
    var batchLimit = 1
    var protobufAppend = false
    var zstd = false
    private let joiner = MessageJoiner()
    private var events: ChannelEvents?

    public private(set) var isClosed = false

    init(address: String, socket: any Socket, transport: Transport, isForFiles: Bool = false) {
        self.address = address
        self.socket = socket
        self.transport = transport
        self.isForFiles = isForFiles
    }

    func listen(_ events: ChannelEvents) {
        self.events = events
    }

    /// Throws before anything is sent when the request is too long.
    func send(id: String, _ operation: RemoteOperation) throws(ProtocolError) {
        let segments = try splitMessage(encodeRequest(id: id, operation))
        if isClosed { return }
        for segment in segments { socket.send(try transport.sending.encrypt(segment)) }
    }

    /// One segment on a connection for files.
    func send(segment: [UInt8]) {
        if isClosed { return }
        guard let sealed = try? transport.sending.encrypt(segment) else { return close() }
        socket.send(sealed)
    }

    func receive(_ data: [UInt8]?) {
        if isClosed { return }
        guard let data else { return close() }
        let allowBatch = !isForFiles && joiner.isEmpty
        let joined: JSONValue?
        do {
            let segment = try transport.receiving.decrypt(data)
            if isForFiles && joiner.isEmpty, let part = try readFileSegment(segment) {
                events?.active()
                events?.receivedSegment(part)
                return
            }
            joined = try joiner.add(segment, protobufAppend: !isForFiles && protobufAppend, zstd: !isForFiles && zstd)
        } catch {
            return close()
        }
        events?.active()
        guard let joined else { return }
        guard let messages = decodeMessages(joined, allowBatch: allowBatch, batchLimit: batchLimit) else { return close() }
        for message in messages {
            if isClosed { return }
            events?.received(message)
        }
    }

    public func close() {
        if isClosed { return }
        isClosed = true
        socket.close()
        // What listens usually holds this channel, so it is let go here.
        let events = events
        self.events = nil
        events?.closed()
    }
}

/// One address, from opening the socket until it proved to be the computer.
@LogicActor
final class Attempt: SocketEvents, Cancellable {
    private let address: String
    private let computerKey: [UInt8]
    private let device: KeyPair
    private let tools: any ConnectionTools
    private let isForFiles: Bool
    private let onDone: @LogicActor (Attempt, Channel?) -> Void
    private var handshake: Handshake?
    private var channel: Channel?
    private var isOver = false
    private var started: Int64 = 0
    /// Set before `onDone` is called without a channel.
    private(set) var failure = ProbeOutcome.silent
    private var timeout: (any Cancellable)?
    private var socket: (any Socket)?

    init(
        address: String,
        computerKey: [UInt8],
        device: KeyPair,
        tools: any ConnectionTools,
        isForFiles: Bool = false,
        onDone: @escaping @LogicActor (Attempt, Channel?) -> Void
    ) {
        self.address = address
        self.computerKey = computerKey
        self.device = device
        self.tools = tools
        self.isForFiles = isForFiles
        self.onDone = onDone
    }

    /// Milliseconds since the start.
    var took: Int64 { tools.uptime() - started }

    func start() {
        started = tools.uptime()
        timeout = tools.after(handshakeTimeout) { self.fail(.silent) }
        socket = tools.openSocket("ws://\(address)\(isForFiles ? RemoteWire.filesPath : RemoteWire.path)", self)
    }

    func opened() {
        if isOver || handshake != nil { return }
        do {
            let ephemeral = try KeyPair(privateKey: tools.randomBytes(32))
            let first = try Handshake(local: device, ephemeral: ephemeral, remotePublicKey: computerKey)
            handshake = first
            socket?.send(first.message)
        } catch {
            fail(.stranger)
        }
    }

    func received(_ data: [UInt8]?) {
        if let channel { return channel.receive(data) }
        if isOver { return }
        guard let data, let handshake, let socket, let transport = try? handshake.finish(data) else { return fail(.stranger) }
        isOver = true
        timeout?.cancel()
        let opened = Channel(address: address, socket: socket, transport: transport, isForFiles: isForFiles)
        channel = opened
        onDone(self, opened)
    }

    func closed(_ reason: CloseReason) {
        if let channel { channel.close() } else { fail(judge(reason, hasOpened: handshake != nil, took: took)) }
    }

    /// Without telling anyone.
    func cancel() {
        if isOver { return }
        isOver = true
        timeout?.cancel()
        socket?.close()
    }

    private func fail(_ why: ProbeOutcome) {
        if isOver { return }
        failure = why
        cancel()
        onDone(self, nil)
    }
}

/// Tries every address at once and keeps the first that proves to be the computer. `onResult` gets nil
/// when none does. It is called once, and not at all after cancelling.
@LogicActor
func raceChannels(
    addresses: [String],
    computerKey: [UInt8],
    device: KeyPair,
    tools: any ConnectionTools,
    onResult: @escaping @LogicActor (Channel?) -> Void
) -> any Cancellable {
    if addresses.isEmpty { return tools.after(0) { onResult(nil) } }
    let race = Race(onResult: onResult)
    race.start(addresses, computerKey: computerKey, device: device, tools: tools)
    return race
}

@LogicActor
private final class Race: Cancellable {
    private var open: [Attempt] = []
    private let onResult: @LogicActor (Channel?) -> Void

    init(onResult: @escaping @LogicActor (Channel?) -> Void) {
        self.onResult = onResult
    }

    func start(_ addresses: [String], computerKey: [UInt8], device: KeyPair, tools: any ConnectionTools) {
        let attempts = addresses.map { address in
            Attempt(address: address, computerKey: computerKey, device: device, tools: tools) { attempt, channel in self.done(attempt, channel) }
        }
        open = attempts
        attempts.forEach { $0.start() }
    }

    func cancel() {
        let open = open
        self.open = []
        open.forEach { $0.cancel() }
    }

    private func done(_ attempt: Attempt, _ channel: Channel?) {
        open.removeAll { $0 === attempt }
        if let channel {
            cancel()
            onResult(channel)
        } else if open.isEmpty {
            onResult(nil)
        }
    }
}
