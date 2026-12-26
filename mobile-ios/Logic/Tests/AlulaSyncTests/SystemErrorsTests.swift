#if canImport(Darwin)
import AlulaConnection
import Darwin
import Foundation
import Testing

/// Asks the real system, on this computer only: what it says is written down nowhere.
struct SystemErrorsTests {
    private struct End: Sendable {
        let reason: CloseReason
        let words: String
    }

    private final class Listener: NSObject, URLSessionWebSocketDelegate {
        private let ends: AsyncStream<End>.Continuation

        init(_ ends: AsyncStream<End>.Continuation) {
            self.ends = ends
        }

        func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: (any Error)?) {
            let (response, url) = (task.response, task.originalRequest?.url)
            Task { [ends] in
                let reason = await CloseReason.find(error: error, response: response, url: url)
                ends.yield(End(reason: reason, words: String(describing: error)))
            }
        }
    }

    private func connect(to port: UInt16) async throws -> End {
        let (stream, ends) = AsyncStream.makeStream(of: End.self)
        let task = URLSession(configuration: .ephemeral).webSocketTask(with: try #require(URL(string: "ws://127.0.0.1:\(port)/v1")))
        task.delegate = Listener(ends)
        task.resume()
        return try #require(await stream.first { _ in true })
    }

    /// A port of this computer, and the socket that is bound to it.
    private func bindPort() throws -> (socket: Int32, port: UInt16) {
        let server = socket(AF_INET, SOCK_STREAM, 0)
        var address = sockaddr_in()
        address.sin_family = sa_family_t(AF_INET)
        address.sin_addr.s_addr = inet_addr("127.0.0.1")
        var size = socklen_t(MemoryLayout<sockaddr_in>.size)
        let result = withUnsafeMutablePointer(to: &address) { pointer in
            pointer.withMemoryRebound(to: sockaddr.self, capacity: 1) { bind(server, $0, size) + getsockname(server, $0, &size) }
        }
        try #require(result == 0)
        return (server, UInt16(bigEndian: address.sin_port))
    }

    /// Takes every connection, reads the request if there is an answer to it, and hangs up.
    private func serve(_ answer: String?) throws -> UInt16 {
        let (server, port) = try bindPort()
        try #require(listen(server, 8) == 0)
        Thread.detachNewThread {
            while true {
                let client = accept(server, nil, nil)
                if client < 0 { return }
                if let answer {
                    var request = [UInt8](repeating: 0, count: 4096)
                    _ = recv(client, &request, request.count, 0)
                    _ = send(client, answer, answer.utf8.count, 0)
                }
                close(client)
            }
        }
        return port
    }

    @Test(.timeLimit(.minutes(1))) func knowsAPortThatNothingListensOn() async throws {
        let (server, port) = try bindPort()
        close(server)
        let end = try await connect(to: port)
        #expect(end.reason == .refused, "\(end.words)")
    }

    @Test(.timeLimit(.minutes(1))) func knowsAConnectionThatEndsWithoutAnAnswer() async throws {
        let end = try await connect(to: serve(nil))
        #expect(end.reason == .ended, "\(end.words)")
    }

    @Test(.timeLimit(.minutes(1))) func knowsAnAnswerThatIsNoWebSocket() async throws {
        let end = try await connect(to: serve("HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\n\r\n"))
        #expect(end.reason == .noWebSocket, "\(end.words)")
    }
}
#endif
