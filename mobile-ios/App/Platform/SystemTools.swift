import AlulaConnection
import Foundation
import Security

/// Brings the network and the clock to the logic.
@LogicActor
final class SystemTools: ConnectionTools {
    private let queue: LogicQueue
    private let session: URLSession
    private let clock = ContinuousClock()
    private let start: ContinuousClock.Instant

    init(queue: LogicQueue) {
        self.queue = queue
        start = clock.now
        // Nothing is worth keeping on disk, and what is sent is encrypted already.
        session = URLSession(configuration: .ephemeral)
    }

    func openSocket(_ url: String, _ events: any SocketEvents) -> any Socket {
        // Some IPv6 addresses cannot be written in a URL. The others are tried all the same.
        guard let url = URL(string: url), url.scheme == "ws" else {
            queue.post { events.closed(.unreached) }
            return NoSocket()
        }
        return SystemSocket(session.webSocketTask(with: url), events, queue)
    }

    func randomBytes(_ length: Int) -> [UInt8] {
        var bytes = [UInt8](repeating: 0, count: length)
        precondition(SecRandomCopyBytes(kSecRandomDefault, length, &bytes) == errSecSuccess)
        return bytes
    }

    func createId() -> String {
        UUID().uuidString.lowercased()
    }

    func after(_ delay: Int64, _ run: @escaping @LogicActor () -> Void) -> any Cancellable {
        Timer(Task { @LogicActor in
            try? await Task.sleep(for: .milliseconds(delay))
            if !Task.isCancelled { run() }
        })
    }

    func uptime() -> Int64 {
        let (seconds, attoseconds) = (clock.now - start).components
        return seconds * 1000 + attoseconds / 1_000_000_000_000_000
    }

    func now() -> Int64 {
        Int64(Date().timeIntervalSince1970 * 1000)
    }
}

@LogicActor
private final class Timer: Cancellable {
    private let task: Task<Void, Never>

    init(_ task: Task<Void, Never>) {
        self.task = task
    }

    func cancel() {
        task.cancel()
    }
}

@LogicActor
private final class NoSocket: Socket {
    func send(_ data: [UInt8]) {}
    func close() {}
}

@LogicActor
private final class SystemSocket: Socket {
    private let task: URLSessionWebSocketTask

    init(_ task: URLSessionWebSocketTask, _ events: any SocketEvents, _ queue: LogicQueue) {
        self.task = task
        // The task keeps its delegate until it has ended.
        task.delegate = SocketDelegate(events, queue)
        task.resume()
    }

    func send(_ data: [UInt8]) {
        // A socket that cannot send reports its end as well.
        task.send(.data(Data(data))) { _ in }
    }

    func close() {
        task.cancel(with: .normalClosure, reason: nil)
    }
}

private final class SocketDelegate: NSObject, URLSessionWebSocketDelegate {
    private let events: any SocketEvents
    private let queue: LogicQueue

    init(_ events: any SocketEvents, _ queue: LogicQueue) {
        self.events = events
        self.queue = queue
    }

    func urlSession(_ session: URLSession, webSocketTask task: URLSessionWebSocketTask, didOpenWithProtocol protocol: String?) {
        queue.post { [events] in events.opened() }
        receive(from: task)
    }

    // Comes last, however the connection ended.
    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: (any Error)?) {
        let reason = Self.reason(of: error, response: task.response)
        queue.post { [events] in events.closed(reason) }
    }

    /// The system names the error in several ways, with the one of the socket underneath.
    private static func reason(of error: (any Error)?, response: URLResponse?) -> CloseReason {
        if let response = response as? HTTPURLResponse, response.statusCode != 101 { return .noWebSocket }
        guard let error = error as NSError? else { return .ended }
        switch socketError(in: error) {
        case ECONNREFUSED: return .refused
        case ETIMEDOUT, EHOSTUNREACH, ENETUNREACH, EHOSTDOWN, ENETDOWN: return .unreached
        default: break
        }
        guard error.domain == NSURLErrorDomain else { return .ended }
        switch URLError.Code(rawValue: error.code) {
        case .badServerResponse: return .noWebSocket
        case .cannotConnectToHost, .timedOut, .notConnectedToInternet, .cannotFindHost, .dnsLookupFailed, .dataNotAllowed: return .unreached
        default: return .ended
        }
    }

    private static func socketError(in error: NSError) -> Int32? {
        if error.domain == NSPOSIXErrorDomain { return Int32(error.code) }
        if error.userInfo["_kCFStreamErrorDomainKey"] as? Int == 1, let code = error.userInfo["_kCFStreamErrorCodeKey"] as? Int { return Int32(code) }
        return (error.userInfo[NSUnderlyingErrorKey] as? NSError).flatMap(socketError)
    }

    private func receive(from task: URLSessionWebSocketTask) {
        task.receive { result in
            guard case .success(let message) = result else {
                task.cancel()
                return
            }
            var data: [UInt8]?
            if case .data(let received) = message { data = [UInt8](received) }
            self.queue.post { [events = self.events, data] in events.received(data) }
            self.receive(from: task)
        }
    }
}
