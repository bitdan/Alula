import AlulaConnection
import Foundation
import Security

/// Brings the network and the clock to the logic.
@LogicActor
final class SystemTools: ConnectionTools, WebSocketTransport {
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
        let (response, url) = (task.response, task.originalRequest?.url)
        Task { [events, queue] in
            let reason = await CloseReason.find(error: error, response: response, url: url)
            queue.post { events.closed(reason) }
        }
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
