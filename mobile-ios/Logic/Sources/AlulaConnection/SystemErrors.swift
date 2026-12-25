#if canImport(Darwin)
import Foundation

// Here and not in the app, so that a test on macOS can ask the real system.

public extension CloseReason {
    /// From what the system says at the end of a WebSocket task.
    init(error: (any Error)?, response: URLResponse?) {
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

/// The error of the socket, which the system puts at the top, underneath, or both.
private func socketError(in error: NSError) -> Int32? {
    if error.domain == NSPOSIXErrorDomain { return Int32(error.code) }
    let posix = 1
    if error.userInfo["_kCFStreamErrorDomainKey"] as? Int == posix, let code = error.userInfo["_kCFStreamErrorCodeKey"] as? Int { return Int32(code) }
    return (error.userInfo[NSUnderlyingErrorKey] as? NSError).flatMap(socketError)
}
#endif
