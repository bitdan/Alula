// What this module needs from the system. What the system reports must never arrive in the middle of a call.

/// The part of a WebSocket this app uses.
@LogicActor
public protocol Socket: AnyObject {
    func send(_ data: [UInt8])
    func close()
}

/// `Sendable`, because the system reports from threads of its own.
@LogicActor
public protocol SocketEvents: AnyObject, Sendable {
    func opened()
    /// Nil stands for a text message, which the protocol does not have.
    func received(_ data: [UInt8]?)
    /// Also when it never opened, which is when `reason` says something.
    func closed(_ reason: CloseReason)
}

/// How far a socket came that never opened.
public enum CloseReason: Sendable {
    /// The other side said that nothing listens on this port.
    case refused
    /// There was no connection: no answer in time, or no way there.
    case unreached
    /// Something answered, but not as a WebSocket.
    case noWebSocket
    /// There was a connection, and it ended without an answer. Also for a socket that did open.
    case ended
}

@LogicActor
public protocol Cancellable: AnyObject {
    func cancel()
}

@LogicActor
public protocol ConnectionTools: AnyObject {
    /// Keeps `events` until the socket has closed.
    func openSocket(_ url: String, _ events: any SocketEvents) -> any Socket
    /// Must come from the system's secure random source.
    func randomBytes(_ length: Int) -> [UInt8]
    func createId() -> String
    /// Runs once after `delay` milliseconds. Must also work while the app is in the background.
    func after(_ delay: Int64, _ run: @escaping @LogicActor () -> Void) -> any Cancellable
    /// Milliseconds that only ever go forward, also while the device sleeps.
    func uptime() -> Int64
    /// Unix milliseconds.
    func now() -> Int64
}
