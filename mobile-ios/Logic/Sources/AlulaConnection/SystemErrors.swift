#if canImport(Darwin)
import Foundation
import Network

// Here and not in the app, so that a test on macOS can ask the real system.

public extension CloseReason {
    /// From what the system says at the end of a WebSocket task to `url`.
    ///
    /// For a WebSocket it only says that it could not connect, and leaves out the error of the socket. That can
    /// be a port that nothing listens on as well as a computer that is not there, so this asks once more.
    static func find(error: (any Error)?, response: URLResponse?, url: URL?) async -> CloseReason {
        if let error = error as NSError?, error.domain == NSURLErrorDomain, error.code == NSURLErrorCannotConnectToHost,
            socketError(in: error) == nil, let url {
            return await connect(to: url)
        }
        return CloseReason(error: error, response: response)
    }

    private init(error: (any Error)?, response: URLResponse?) {
        if let response = response as? HTTPURLResponse, response.statusCode != 101 {
            self = .noWebSocket
            return
        }
        guard let error = error as NSError? else {
            self = .ended
            return
        }
        switch socketError(in: error) {
        case ECONNREFUSED:
            self = .refused
            return
        case ETIMEDOUT, EHOSTUNREACH, ENETUNREACH, EHOSTDOWN, ENETDOWN:
            self = .unreached
            return
        default: break
        }
        guard error.domain == NSURLErrorDomain else {
            self = .ended
            return
        }
        switch URLError.Code(rawValue: error.code) {
        case .badServerResponse: self = .noWebSocket
        case .cannotConnectToHost, .timedOut, .notConnectedToInternet, .cannotFindHost, .dnsLookupFailed, .dataNotAllowed: self = .unreached
        default: self = .ended
        }
    }
}

/// Why there is no connection to the address of `url`. Unlike a WebSocket task, this gets the error of the socket.
private func connect(to url: URL) async -> CloseReason {
    guard let host = url.host(), let number = UInt16(exactly: url.port ?? 80), let port = NWEndpoint.Port(rawValue: number) else {
        return .unreached
    }
    let (answers, answer) = AsyncStream.makeStream(of: CloseReason.self)
    let connection = NWConnection(host: NWEndpoint.Host(host), port: port, using: .tcp)
    connection.stateUpdateHandler = { state in
        switch state {
        // It would go on trying after a refusal, so that is not a failure to it.
        case .waiting(.posix(.ECONNREFUSED)), .failed(.posix(.ECONNREFUSED)): answer.yield(.refused)
        case .waiting, .failed, .ready: answer.yield(.unreached)
        default: break
        }
    }
    connection.start(queue: .global())
    let deadline = Task {
        try? await Task.sleep(for: .seconds(3))
        answer.yield(.unreached)
    }
    defer {
        deadline.cancel()
        connection.cancel()
    }
    return await answers.first { _ in true } ?? .unreached
}

/// The error of the socket, which the system puts at the top, underneath, or both.
private func socketError(in error: NSError) -> Int32? {
    if error.domain == NSPOSIXErrorDomain { return Int32(error.code) }
    let posix = 1
    if error.userInfo["_kCFStreamErrorDomainKey"] as? Int == posix, let code = error.userInfo["_kCFStreamErrorCodeKey"] as? Int { return Int32(code) }
    return (error.userInfo[NSUnderlyingErrorKey] as? NSError).flatMap(socketError)
}
#endif
