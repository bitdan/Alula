import AlulaProtocol

/// What is sent, read piece by piece.
@LogicActor
public protocol FileReader: AnyObject {
    /// Exactly `length` bytes. Nil when they cannot be read.
    func read(at: Int64, length: Int) -> [UInt8]?
    func close()
}

/// What is received, added to what is already there.
@LogicActor
public protocol FileWriter: AnyObject {
    /// False when it could not be written.
    func append(_ data: [UInt8]) -> Bool
    func close()
}

public enum MoveEnd: Equatable, Sendable {
    /// All of it is here. Nobody has checked it yet.
    case received
    /// The computer says what became of it.
    case settled(TransferItem)
    /// The computer does not know it, or not as something to move now.
    case refused
    /// It could not be read, or not be written, on this device.
    case deviceFailed
    /// The connection broke. It goes on where it stopped.
    case interrupted
}

/// The computer hangs up after 45 seconds without a word.
private let pingEvery: Int64 = 15_000
/// The computer may first have to read again what it already has, and that can be a lot.
private let silentAfter: Int64 = 60_000
/// Many small files follow each other, and each new connection takes some round trips.
private let idleAfter: Int64 = 20_000
/// The computer wants to hear at least every 512 KiB.
private let tellEvery: Int64 = 256 * 1024
/// Everything runs one after the other, so other things get their turn after this many pieces.
private let piecesAtOnce = 8

/// Moves the content of one file at a time, on a connection of its own. It is opened when needed.
@LogicActor
public final class FileMover {
    @LogicActor
    private final class Job {
        let item: String
        let size: Int64
        let window: Int64
        let reader: (any FileReader)?
        let writer: (any FileWriter)?
        var at: Int64
        /// What the receiver has said it has, or what the computer was told.
        var told: Int64
        var isAccepted = false
        /// More pieces are already on their way to being sent.
        var isFilling = false
        let onProgress: @LogicActor (Int64) -> Void
        let onEnd: @LogicActor (MoveEnd) -> Void

        init(
            item: String, size: Int64, window: Int64, reader: (any FileReader)?, writer: (any FileWriter)?, at: Int64,
            onProgress: @escaping @LogicActor (Int64) -> Void, onEnd: @escaping @LogicActor (MoveEnd) -> Void
        ) {
            self.item = item
            self.size = size
            self.window = window
            self.reader = reader
            self.writer = writer
            self.at = at
            told = at
            self.onProgress = onProgress
            self.onEnd = onEnd
        }

        var request: RemoteOperation { reader == nil ? .transferGet(item: item, at: at) : .transferPut(item: item) }
        var isComplete: Bool { isAccepted && at == size }
    }

    private let computerKey: [UInt8]
    private let device: KeyPair
    private let tools: any ConnectionTools
    private var job: Job?
    /// The request that `job` waits for.
    private var asked: String?
    private var attempt: Attempt?
    private var channel: Channel?
    private var timer: (any Cancellable)?
    private var heardAt: Int64 = 0
    private var idleSince: Int64 = 0

    public init(computerKey: [UInt8], device: KeyPair, tools: any ConnectionTools) {
        self.computerKey = computerKey
        self.device = device
        self.tools = tools
    }

    public var isMoving: Bool { job != nil }

    /// The computer says where to begin. `onEnd` is called once, unless cancelled.
    public func send(
        _ address: String, item: String, size: Int64, window: Int64, from reader: any FileReader,
        onProgress: @escaping @LogicActor (_ have: Int64) -> Void, onEnd: @escaping @LogicActor (MoveEnd) -> Void
    ) {
        start(address, Job(item: item, size: size, window: window, reader: reader, writer: nil, at: 0, onProgress: onProgress, onEnd: onEnd))
    }

    /// `at` is how much of it is already here.
    public func receive(
        _ address: String, item: String, size: Int64, at: Int64, into writer: any FileWriter,
        onProgress: @escaping @LogicActor (_ have: Int64) -> Void, onEnd: @escaping @LogicActor (MoveEnd) -> Void
    ) {
        start(address, Job(item: item, size: size, window: 0, reader: nil, writer: writer, at: at, onProgress: onProgress, onEnd: onEnd))
    }

    /// Forgets the file without calling anyone.
    public func cancel() {
        guard let job else { return }
        leave(job)
        // Otherwise the content would go on, or be missed.
        if !job.isComplete { hangUp() }
    }

    public func close() {
        if let job { leave(job) }
        hangUp()
    }

    private func start(_ address: String, _ job: Job) {
        cancel()
        self.job = job
        if let channel, channel.address == address { return ask() }
        hangUp()
        let attempt = Attempt(address: address, computerKey: computerKey, device: device, tools: tools, isForFiles: true) { [weak self] _, opened in
            guard let self else { return }
            self.attempt = nil
            guard let opened else { return end(.interrupted) }
            adopt(opened)
            ask()
        }
        self.attempt = attempt
        attempt.start()
    }

    private func adopt(_ channel: Channel) {
        self.channel = channel
        heardAt = tools.uptime()
        channel.listen(ChannelEvents(
            active: { [weak self] in
                guard let self else { return }
                heardAt = tools.uptime()
            },
            received: { [weak self] in self?.receive($0) },
            receivedSegment: { [weak self] in self?.receive($0) },
            closed: { [weak self, weak channel] in
                guard let self, self.channel === channel else { return }
                self.channel = nil
                timer?.cancel()
                end(.interrupted)
            }
        ))
        watch()
    }

    /// Says that this side is there, and finds out when the other one is not.
    private func watch() {
        timer?.cancel()
        timer = tools.after(pingEvery) { [weak self] in
            guard let self else { return }
            let now = tools.uptime()
            let isIdle = job == nil && now - idleSince >= idleAfter
            if isIdle || now - heardAt >= silentAfter { return hangUp(.interrupted) }
            try? channel?.send(id: tools.createId(), .ping())
            watch()
        }
    }

    private func ask() {
        guard let job else { return }
        let id = tools.createId()
        asked = id
        try? channel?.send(id: id, job.request)
    }

    private func receive(_ message: ComputerMessage) {
        switch message {
        case .response(let id, let outcome):
            guard let job, id == asked else { return }
            asked = nil
            switch outcome {
            case .success(let data): accepted(job, decodeHave(data))
            case .failure: end(.refused)
            }
        case .transfers(let items):
            guard let job, let item = items.first(where: { $0.id == job.item && $0.state.isOver }) else { return }
            // Content may still be on its way, one way or the other.
            if job.isComplete { end(.settled(item)) } else { hangUp(.settled(item)) }
        case .bye:
            hangUp(.interrupted)
        default:
            break
        }
    }

    private func accepted(_ job: Job, _ have: Int64) {
        guard have >= 0, have <= job.size, job.writer == nil || have == job.at else { return hangUp(.interrupted) }
        job.isAccepted = true
        job.at = have
        job.told = have
        job.onProgress(have)
        if job.reader != nil { fill(job) } else if have == job.size { end(.received) }
    }

    private func receive(_ segment: FileSegment) {
        guard let job else { return }
        switch segment {
        case .have(let count):
            guard job.reader != nil, count >= job.told, count <= job.at else { return }
            job.told = count
            job.onProgress(count)
            if !job.isFilling { fill(job) }
        case .content(let data):
            guard let writer = job.writer else { return }
            guard job.isAccepted, job.at + Int64(data.count) <= job.size else { return hangUp(.interrupted) }
            guard writer.append(data) else { return hangUp(.deviceFailed) }
            job.at += Int64(data.count)
            if job.at < job.size && job.at - job.told < tellEvery { return }
            job.told = job.at
            channel?.send(segment: writeHave(job.at))
            job.onProgress(job.at)
            if job.at == job.size { end(.received) }
        }
    }

    /// As much as the computer lets on its way.
    private func fill(_ job: Job) {
        job.isFilling = false
        guard let reader = job.reader else { return }
        for _ in 0..<piecesAtOnce {
            let length = Int(min(Int64(maxSegmentContent), job.size - job.at, job.window - (job.at - job.told)))
            if length <= 0 { return }
            guard let data = reader.read(at: job.at, length: length) else { return hangUp(.deviceFailed) }
            channel?.send(segment: writeContent(data))
            job.at += Int64(length)
        }
        job.isFilling = true
        _ = tools.after(0) { [weak self] in
            guard let self, self.job === job else { return }
            fill(job)
        }
    }

    private func end(_ how: MoveEnd) {
        guard let job else { return }
        leave(job)
        job.onEnd(how)
    }

    private func leave(_ job: Job) {
        self.job = nil
        asked = nil
        idleSince = tools.uptime()
        job.reader?.close()
        job.writer?.close()
    }

    /// The connection is gone by the time that anyone hears of `how`.
    private func hangUp(_ how: MoveEnd? = nil) {
        timer?.cancel()
        let (attempt, channel) = (attempt, channel)
        self.attempt = nil
        self.channel = nil
        attempt?.cancel()
        channel?.close()
        if let how { end(how) }
    }
}
