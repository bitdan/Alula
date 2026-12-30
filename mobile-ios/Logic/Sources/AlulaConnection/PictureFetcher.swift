import AlulaProtocol

/// What to ask the computer for. `entry` has to list the picture `image`.
public struct PictureRequest: Equatable, Sendable {
    public var session: String
    public var gen: String
    public var entry: String
    public var image: String
    public var size: PictureSize

    public init(session: String, gen: String, entry: String, image: String, size: PictureSize) {
        self.session = session
        self.gen = gen
        self.entry = entry
        self.image = image
        self.size = size
    }

    var operation: RemoteOperation { .mediaGet(session: session, gen: gen, entry: entry, image: image, size: size) }
}

public enum FetchEnd: Equatable, Sendable {
    case fetched([UInt8])
    case missing(PictureLoss)
    /// The conversation is another one by now, or has no such picture.
    case refused
    case interrupted
}

/// The computer hangs up after 45 seconds without a word.
private let pingEvery: Int64 = 15_000
private let silentAfter: Int64 = 30_000
/// Whoever scrolls on soon wants more pictures, and each new connection takes some round trips.
private let idleAfter: Int64 = 20_000
/// The computer wants to hear at least every 512 KiB.
private let tellEvery: Int64 = 256 * 1024
/// Asked for at once. The next one then follows without a round trip in between.
private let inFlight = 4

/// Gets the pictures of conversations, on a connection of its own. It is opened when needed.
@LogicActor
public final class PictureFetcher {
    @LogicActor
    private final class Job {
        let ask: PictureRequest
        let progress: @LogicActor (Int) -> Void
        let onEnd: @LogicActor (FetchEnd) -> Void
        var id = ""
        var percent = -1

        func report() {
            guard ask.size == .full, let size else { return }
            let next = min(99, 100 * data.count / size)
            if next != percent {
                percent = next
                progress(next)
            }
        }
        /// Nil until the computer has said how much comes.
        var size: Int?
        var data: [UInt8] = []

        init(_ ask: PictureRequest, _ progress: @escaping @LogicActor (Int) -> Void, _ onEnd: @escaping @LogicActor (FetchEnd) -> Void) {
            self.ask = ask
            self.progress = progress
            self.onEnd = onEnd
        }
    }

    private let computerKey: [UInt8]
    private let device: KeyPair
    private let tools: any ConnectionTools
    private var address = ""
    private var waiting: [Job] = []
    /// The computer answers these in this order, one whole picture after another.
    private var asked: [Job] = []
    private var attempt: Attempt?
    private var channel: Channel?
    private var timer: (any Cancellable)?
    private var heardAt: Int64 = 0
    private var idleSince: Int64 = 0
    /// On this connection, of all pictures together.
    private var received: Int64 = 0
    private var told: Int64 = 0

    public init(computerKey: [UInt8], device: KeyPair, tools: any ConnectionTools) {
        self.computerKey = computerKey
        self.device = device
        self.tools = tools
    }

    /// `onEnd` is called once, unless `close` comes first.
    public func fetch(_ address: String, _ ask: PictureRequest, progress: @escaping @LogicActor (Int) -> Void = { _ in }, onEnd: @escaping @LogicActor (FetchEnd) -> Void) {
        let job = Job(ask, progress, onEnd)
        // The user looks at this one, while the others are only on the screen.
        if ask.size == .full { waiting.insert(job, at: 0) } else { waiting.append(job) }
        if address != self.address { hangUp() }
        self.address = address
        work()
    }

    /// Forgets everything without calling anyone.
    public func close() {
        hangUp()
        waiting = []
    }

    private func work() {
        guard let channel else {
            if attempt == nil && !waiting.isEmpty { connect() }
            return
        }
        while asked.count < inFlight && !waiting.isEmpty {
            let job = waiting.removeFirst()
            job.id = tools.createId()
            asked.append(job)
            try? channel.send(id: job.id, job.ask.operation)
        }
    }

    private func connect() {
        let attempt = Attempt(address: address, computerKey: computerKey, device: device, tools: tools, isForFiles: true) { [weak self] _, opened in
            guard let self else { return }
            self.attempt = nil
            guard let opened else { return endAll() }
            adopt(opened)
            work()
        }
        self.attempt = attempt
        attempt.start()
    }

    private func adopt(_ channel: Channel) {
        self.channel = channel
        received = 0
        told = 0
        heardAt = tools.uptime()
        idleSince = heardAt
        channel.listen(ChannelEvents(
            active: { [weak self] in
                guard let self else { return }
                heardAt = tools.uptime()
            },
            received: { [weak self] in self?.receive($0) },
            receivedSegment: { [weak self] in self?.receive($0) },
            closed: { [weak self, weak channel] in
                guard let self, self.channel === channel else { return }
                giveUp()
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
            if asked.isEmpty && now - idleSince >= idleAfter { return hangUp() }
            if now - heardAt >= silentAfter { return giveUp() }
            try? channel?.send(id: tools.createId(), .ping())
            watch()
        }
    }

    private func receive(_ message: ComputerMessage) {
        switch message {
        case .response(let id, let outcome):
            // Also the answer to a ping.
            guard let job = asked.first, id == job.id, job.size == nil else { return }
            switch outcome {
            case .success(let data): answered(job, decodePictureAnswer(data))
            case .failure: end(job, .refused)
            }
        case .bye:
            giveUp()
        default:
            break
        }
    }

    private func answered(_ job: Job, _ answer: PictureAnswer) {
        switch answer {
        case .missing(let why):
            end(job, .missing(why))
        case .follows(let bytes) where bytes > 0 && bytes <= maxPictureBytes:
            job.size = Int(bytes)
            job.data.reserveCapacity(Int(bytes))
            job.report()
        case .follows:
            // What follows cannot be skipped.
            asked.removeFirst()
            job.onEnd(.missing(.broken))
            giveUp()
        }
    }

    private func receive(_ segment: FileSegment) {
        guard case .content(let data) = segment else { return }
        guard let job = asked.first, let size = job.size, data.count <= size - job.data.count else { return giveUp() }
        job.data += data
        job.report()
        received += Int64(data.count)
        if received - told >= tellEvery {
            told = received
            channel?.send(segment: writeHave(received))
        }
        if job.data.count == size { end(job, .fetched(job.data)) }
    }

    private func end(_ job: Job, _ how: FetchEnd) {
        asked.removeAll { $0 === job }
        idleSince = tools.uptime()
        job.onEnd(how)
        work()
    }

    private func giveUp() {
        hangUp()
        endAll()
    }

    private func endAll() {
        let left = waiting
        waiting = []
        left.forEach { $0.onEnd(.interrupted) }
    }

    /// What was asked for waits for the next connection.
    private func hangUp() {
        timer?.cancel()
        let (attempt, channel) = (attempt, channel)
        self.attempt = nil
        self.channel = nil
        for job in asked {
            job.size = nil
            job.data = []
        }
        waiting = asked + waiting
        asked = []
        attempt?.cancel()
        channel?.close()
    }
}
