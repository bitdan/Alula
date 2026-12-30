import AlulaProtocol

private let protocolVersion = RemoteWire.version

public enum LinkStatus: String, Sendable {
    case connecting
    case online
    /// The connection broke a moment ago.
    case reconnecting
    /// This device has no network.
    case noNetwork = "no_network"
    /// There is a network, but no address of the computer answers.
    case unreachable
    /// The computer said goodbye: Alula was closed.
    case quit
    /// The computer said goodbye: remote control was switched off.
    case disabled

    // Final until the user or a return to the foreground tries again.
    case replaced
    case updateApp = "update_app"
    case updateComputer = "update_computer"

    /// Final.
    case revoked

    var isRetrying: Bool {
        switch self {
        case .connecting, .reconnecting, .noNetwork, .unreachable, .quit, .disabled: true
        case .online, .replaced, .updateApp, .updateComputer, .revoked: false
        }
    }
}

public enum Reply {
    case success(JSONValue?)
    case failure(RemoteError)
    /// The connection ended before the answer came. The request may or may not have been carried out.
    case lost
    /// Nothing was sent.
    case tooLong
}

@LogicActor
public protocol LinkEvents: AnyObject {
    /// Requests can be made from here on. `address` is the one that led to the computer.
    func online(_ hello: Hello, at address: String)
    func received(_ message: ComputerMessage)
    /// Everything but `LinkStatus.online`, which comes with a greeting.
    func offline(_ status: LinkStatus)
}

public struct LinkOptions: Sendable {
    /// To begin with, see `Link.addresses`.
    public let addresses: [String]
    public let computerKey: [UInt8]
    public let device: KeyPair
    public let appVersion: String

    public init(addresses: [String], computerKey: [UInt8], device: KeyPair, appVersion: String) {
        self.addresses = addresses
        self.computerKey = computerKey
        self.device = device
        self.appVersion = appVersion
    }
}

private let retryDelays: [Int64] = [500, 1000, 2000, 4000, 8000]
private let failuresUntilUnreachable = 3
private let pingInterval: Int64 = 15000

/// Relayed connections were seen to take 1.5 s for an answer.
private let pingTimeout: Int64 = 5000

// In the background the device sleeps most of the time, and being woken costs battery.
private let backgroundPingInterval: Int64 = 300_000
private let backgroundPingTimeout: Int64 = 30000
private let backgroundRetryDelays: [Int64] = retryDelays + [30000, 60000, 300_000]

/// A connection that broke sooner than this counts as a failure, so it cannot cause a tight loop.
private let stableAfter: Int64 = 5000

/// Keeps one computer connected for as long as it is started.
@LogicActor
public final class Link {
    private let options: LinkOptions
    private let tools: any ConnectionTools
    private weak var events: (any LinkEvents)?

    /// All are tried the next time it connects.
    public var addresses: [String]

    private var status = LinkStatus.connecting
    /// Why the computer was away the last time, until it is back. Trying again does not make that untrue.
    private var reason: LinkStatus?
    private var channel: Channel?
    private var attempt: (any Cancellable)?
    private typealias Pending = (id: String, sentAt: Int64, onReply: @LogicActor (Reply) -> Void)
    private var waiting: [Pending] = []
    private var pingBase: Int64 = 0
    private var retryTimer: (any Cancellable)?
    private var pingTimer: (any Cancellable)?
    private var pingDeadline: (any Cancellable)?
    private var currentPingTimeout = pingTimeout
    private var failures = 0
    private var onlineSince: Int64?
    private var isStarted = false
    private var isForeground = true
    /// Stays connected in the background.
    private var isKeptAlive = false
    private var hasNetwork = true
    /// Would be connecting or waiting to, if the app were not asleep.
    private var isPaused = false

    public init(options: LinkOptions, tools: any ConnectionTools) {
        self.options = options
        self.tools = tools
        addresses = options.addresses
    }

    /// Before `start`. Not kept alive by this.
    public func listen(_ events: any LinkEvents) {
        self.events = events
    }

    /// `channel` is a connection that pairing already opened.
    public func start(_ channel: Channel? = nil) {
        if isStarted { return }
        isStarted = true
        if let channel, !channel.isClosed { greet(channel) } else { connect() }
    }

    public func stop() {
        isStarted = false
        disconnect()
    }

    public func retryNow() {
        if !isStarted || status == .online || status == .revoked { return }
        failures = 0
        disconnect()
        if !isAsleep {
            if !hasNetwork { changeStatus(.noNetwork) } else if status != .reconnecting { changeStatus(.connecting) }
        }
        connect()
    }

    /// `keepAlive`: the system lets the app go on in the background, so the connection is kept up.
    /// Without it nothing is tried again until the app is back: nobody would see the result.
    public func setForeground(_ isForeground: Bool, keepAlive: Bool = false) {
        let isKeptAlive = !isForeground && keepAlive
        if self.isForeground == isForeground && self.isKeptAlive == isKeptAlive { return }
        self.isForeground = isForeground
        self.isKeptAlive = isKeptAlive
        pingTimer?.cancel()
        if isForeground {
            if status == .online { ping(pingTimeout) } else { retryNow() }
            return
        }
        stopPingDeadline()
        if !isKeptAlive {
            pauseRetrying()
        } else if status == .online {
            // Tells the computer at once: it would soon give up on a device that has gone quiet.
            ping(backgroundPingTimeout)
        } else if isPaused && status.isRetrying {
            connect()
        }
    }

    /// Call on every change, also from one network to another: the connection may not have survived it.
    public func setNetwork(_ hasNetwork: Bool) {
        self.hasNetwork = hasNetwork
        if !isStarted { return }
        if status == .online {
            if !isAsleep { ping(pingTimeout) }
        } else if hasNetwork {
            if !isAsleep { retryNow() }
        } else if status.isRetrying {
            changeStatus(.noNetwork)
        }
    }

    /// `onReply` is called once, and at once when nothing can be sent.
    public func request(_ operation: RemoteOperation, id: String? = nil, onReply: @escaping @LogicActor (Reply) -> Void = { _ in }) {
        let id = id ?? tools.createId()
        guard let channel, !channel.isClosed else { return onReply(.lost) }
        waiting.append((id, tools.uptime(), onReply))
        do {
            try channel.send(id: id, operation)
        } catch {
            _ = takeWaiting(id)
            onReply(.tooLong)
        }
    }

    private func takeWaiting(_ id: String) -> Pending? {
        waiting.firstIndex { $0.id == id }.map { waiting.remove(at: $0) }
    }

    /// In the background, and not allowed to go on there.
    private var isAsleep: Bool { !isForeground && !isKeptAlive }

    private func pauseRetrying() {
        if !isStarted || !status.isRetrying { return }
        disconnect()
        isPaused = true
    }

    private func connect() {
        retryTimer?.cancel()
        isPaused = isAsleep
        if isPaused { return }
        attempt = raceChannels(
            addresses: addresses, computerKey: options.computerKey, device: options.device, tools: tools
        ) { [weak self] channel in
            guard let self else { return }
            attempt = nil
            if let channel { greet(channel) } else { failed() }
        }
    }

    private func greet(_ channel: Channel) {
        self.channel = channel
        channel.listen(ChannelEvents(
            active: { [weak self] in self?.extendPingDeadline() },
            received: { [weak self] message in self?.receive(message) },
            closed: { [weak self, weak channel] in if let channel { self?.lost(channel) } }
        ))
        startPingDeadline(pingTimeout * 2)
        let address = channel.address
        request(.hello(protocol: protocolVersion, app: options.appVersion, address: address, transfer: true)) { [weak self] reply in
            switch reply {
            case .success(let data): self?.greeted(decodeHello(data), at: address)
            case .failure(let error): self?.refused(error)
            case .lost, .tooLong: break
            }
        }
    }

    private func greeted(_ hello: Hello, at address: String) {
        guard hello.protocol == Int64(protocolVersion) else {
            end(hello.protocol < Int64(protocolVersion) ? .updateComputer : .updateApp)
            return
        }
        channel?.batchLimit = hello.batchLimit
        channel?.protobufAppend = hello.protobufAppend
        channel?.zstd = hello.zstd
        stopPingDeadline()
        onlineSince = tools.uptime()
        status = .online
        reason = nil
        if isKeptAlive { ping(backgroundPingTimeout) } else { schedulePing() }
        events?.online(hello, at: address)
    }

    private func refused(_ error: RemoteError) {
        switch error.code {
        case .notPaired: end(.revoked)
        case .unsupportedVersion: end((error.min ?? 0) > protocolVersion ? .updateApp : .updateComputer)
        default: channel?.close()
        }
    }

    private func receive(_ message: ComputerMessage) {
        switch message {
        case .response(let id, let outcome):
            guard let pending = takeWaiting(id) else { return }
            let onReply = pending.onReply
            if isForeground, status == .online, pingDeadline == nil, pending.sentAt > pingBase {
                schedulePing(from: pending.sentAt)
            }
            switch outcome {
            case .success(let data): onReply(.success(data))
            case .failure(let error): onReply(.failure(error))
            }
        case .bye(let why):
            switch why {
            case .revoked: end(.revoked)
            case .replaced: end(.replaced)
            // Noted first, so losing the connection does not look like a break.
            case .quit: leave(.quit)
            case .disabled: leave(.disabled)
            case nil: channel?.close()
            }
        default:
            events?.received(message)
        }
    }

    private func leave(_ why: LinkStatus) {
        reason = why
        channel?.close()
    }

    private func end(_ final: LinkStatus) {
        let unanswered = drop()
        changeStatus(final)
        unanswered.forEach { $0(.lost) }
    }

    private func lost(_ channel: Channel) {
        if self.channel !== channel { return }
        let wasStable = onlineSince.map { tools.uptime() - $0 >= stableAfter } ?? false
        let unanswered = drop()
        if isStarted {
            if wasStable { failures = 0 }
            if wasStable && reason == nil {
                changeStatus(hasNetwork ? .reconnecting : .noNetwork)
                connect()
            } else {
                failed()
            }
        }
        unanswered.forEach { $0(.lost) }
    }

    private func failed() {
        if !isStarted { return }
        let delays = isKeptAlive ? backgroundRetryDelays : retryDelays
        let delay = delays[min(failures, delays.count - 1)]
        failures += 1
        if failures >= failuresUntilUnreachable && hasNetwork && reason == nil { reason = .unreachable }
        if !hasNetwork {
            changeStatus(.noNetwork)
        } else if let reason {
            changeStatus(reason)
        } else if status == .online {
            changeStatus(.reconnecting)
        }
        retryTimer?.cancel()
        isPaused = isAsleep
        if !isPaused { retryTimer = tools.after(delay) { [weak self] in self?.connect() } }
    }

    private func disconnect() {
        drop().forEach { $0(.lost) }
    }

    /// Ends whatever is open or being opened, without deciding what happens next. Returns those who still
    /// wait for an answer, to be told once the new state is known.
    private func drop() -> [@LogicActor (Reply) -> Void] {
        retryTimer?.cancel()
        pingTimer?.cancel()
        stopPingDeadline()
        let (attempt, channel, unanswered) = (attempt, channel, waiting.map(\.onReply))
        self.attempt = nil
        self.channel = nil
        waiting = []
        onlineSince = nil
        attempt?.cancel()
        channel?.close()
        return unanswered
    }

    private func schedulePing(from sentAt: Int64? = nil) {
        pingTimer?.cancel()
        if isForeground {
            pingBase = sentAt ?? tools.uptime()
            let remaining = max(0, pingInterval - (tools.uptime() - pingBase))
            pingTimer = tools.after(remaining) { [weak self] in self?.ping(pingTimeout) }
        } else if isKeptAlive {
            pingTimer = tools.after(backgroundPingInterval) { [weak self] in self?.ping(backgroundPingTimeout) }
        }
    }

    private func ping(_ timeout: Int64) {
        pingTimer?.cancel()
        startPingDeadline(timeout)
        request(.ping(background: isKeptAlive)) { [weak self] reply in
            if case .lost = reply { return }
            self?.stopPingDeadline()
            self?.schedulePing()
        }
    }

    private func startPingDeadline(_ timeout: Int64) {
        stopPingDeadline()
        currentPingTimeout = timeout
        pingDeadline = tools.after(timeout) { [weak self] in self?.channel?.close() }
    }

    /// Any data proves the connection alive: the answer may be queued behind a very long message.
    private func extendPingDeadline() {
        if pingDeadline != nil { startPingDeadline(currentPingTimeout) }
    }

    private func stopPingDeadline() {
        pingDeadline?.cancel()
        pingDeadline = nil
    }

    private func changeStatus(_ status: LinkStatus) {
        if self.status == status { return }
        self.status = status
        events?.offline(status)
    }
}
