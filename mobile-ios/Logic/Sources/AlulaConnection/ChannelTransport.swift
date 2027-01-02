import AlulaProtocol

public enum ChannelKind: UInt8, Sendable {
    case chat = 0
    case files = 1
}

/// A socket delivers one complete Noise message at a time, including during the handshake.
@LogicActor
public protocol ChannelTransport: AnyObject {
    func openChannel(_ address: String, _ kind: ChannelKind, _ events: any SocketEvents) -> any Socket
}

@LogicActor
public protocol WebSocketTransport: ChannelTransport {
    func openSocket(_ url: String, _ events: any SocketEvents) -> any Socket
}

public extension WebSocketTransport {
    func openChannel(_ address: String, _ kind: ChannelKind, _ events: any SocketEvents) -> any Socket {
        let path = kind == .files ? RemoteWire.filesPath : RemoteWire.path
        return openSocket("ws://\(address)\(path)", events)
    }
}
