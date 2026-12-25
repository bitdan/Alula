import AlulaProtocol

/// What came of trying one address.
public enum ProbeOutcome: String, Sendable {
    /// The computer is there: it has proved that it holds the key.
    case works
    /// Nothing came back.
    case silent
    /// The device at this address said that nothing listens on this port.
    case refused
    /// Something took the connection and ended it at once, without any answer.
    case dropped
    /// Something answers there, but it is not this computer.
    case stranger
    /// This device has no network, so nothing is known about the address.
    case noNetwork = "no_network"
}

public struct ProbeResult: Equatable, Sendable {
    public var outcome: ProbeOutcome
    /// Milliseconds.
    public var took: Int64

    public init(outcome: ProbeOutcome, took: Int64) {
        self.outcome = outcome
        self.took = took
    }
}

/// Up to here the end of a connection counts as "at once". A proxy app that found no way to the computer gives
/// up on its own after some seconds, commonly five. A relayed way there and back was seen to take 1.5 s.
private let atOnce: Int64 = 3000

/// What a socket that ended before the computer proved itself says about the address.
///
/// That there was a connection is no proof that the computer was reached. A proxy app with a virtual network
/// interface takes every connection on the phone itself, and only then looks for a way to the computer. When
/// that fails, all the phone sees is a connection that ends without an HTTP answer. How long that took is the
/// only hint to why: at once when somebody turned it down on the way or at the computer, and after some
/// seconds when nobody answered the proxy app either. It stays a hint, so the texts for it say "may".
///
/// An Alula with another key does open the WebSocket. It cannot read the first message, and hangs up.
func judge(_ reason: CloseReason, hasOpened: Bool, took: Int64) -> ProbeOutcome {
    if hasOpened { return .stranger }
    return switch reason {
    case .noWebSocket: .stranger
    case .refused: .refused
    case .unreached: .silent
    case .ended: took <= atOnce ? .dropped : .silent
    }
}

/// Finds out whether the computer answers at `address`, and hangs up as soon as it proved itself. Nothing is
/// sent after the handshake. Until then the computer does nothing: this device does not count as connected,
/// and a connection that it already has stays. `onResult` is called once, and not at all after cancelling.
@LogicActor
public func probe(
    _ address: String,
    computerKey: [UInt8],
    device: KeyPair,
    tools: any ConnectionTools,
    onResult: @escaping @LogicActor (ProbeResult) -> Void
) -> any Cancellable {
    let attempt = Attempt(address: address, computerKey: computerKey, device: device, tools: tools) { attempt, channel in
        let result = ProbeResult(outcome: channel == nil ? attempt.failure : .works, took: attempt.took)
        channel?.close()
        onResult(result)
    }
    attempt.start()
    return attempt
}
