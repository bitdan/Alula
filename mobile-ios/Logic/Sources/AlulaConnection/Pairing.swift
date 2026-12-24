import AlulaProtocol

private let answerTimeout: Int64 = 10000

/// An answer that got lost may be asked for again: the computer then answers without the secret.
private let maxAttempts = 2

public enum PairResult {
    /// The channel stays open and is ready for a `Link` to take over.
    case paired(Access, Channel)
    case refused(ErrorCode)
    case unreachable
}

/// Connects to the addresses of a pairing link the user has confirmed. `onResult` is called once, unless cancelled.
@LogicActor
public func pairWith(
    _ link: PairingLink,
    device: KeyPair,
    name: String,
    platform: Platform,
    tools: any ConnectionTools,
    onResult: @escaping @LogicActor (PairResult) -> Void
) -> any Cancellable {
    let request = RemoteOperation.pair(secret: link.secret, name: name, platform: platform)
    let pairing = Pairing(link: link, device: device, request: request, tools: tools, onResult: onResult)
    pairing.connect()
    return pairing
}

@LogicActor
private final class Pairing: Cancellable {
    private let link: PairingLink
    private let device: KeyPair
    private let request: RemoteOperation
    private let tools: any ConnectionTools
    private let onResult: @LogicActor (PairResult) -> Void
    private let id: String
    private var attemptsLeft = maxAttempts
    private var channel: Channel?

    /// What to stop when the user has enough of waiting.
    private var current: (any Cancellable)?
    private var isOver = false

    init(
        link: PairingLink,
        device: KeyPair,
        request: RemoteOperation,
        tools: any ConnectionTools,
        onResult: @escaping @LogicActor (PairResult) -> Void
    ) {
        self.link = link
        self.device = device
        self.request = request
        self.tools = tools
        self.onResult = onResult
        id = tools.createId()
    }

    func connect() {
        attemptsLeft -= 1
        current = raceChannels(addresses: link.addresses, computerKey: link.publicKey, device: device, tools: tools) { channel in
            if let channel { self.ask(channel) } else { self.finish(.unreachable) }
        }
    }

    func cancel() {
        isOver = true
        current?.cancel()
        channel?.close()
    }

    private func ask(_ channel: Channel) {
        self.channel = channel
        current = tools.after(answerTimeout) { channel.close() }
        channel.listen(ChannelEvents(
            received: { message in
                guard case .response(self.id, let outcome) = message, !self.isOver else { return }
                self.current?.cancel()
                switch outcome {
                case .success(let data):
                    self.finish(.paired(decodePaired(data), channel))
                case .failure(let error):
                    self.finish(.refused(error.code))
                    channel.close()
                }
            },
            closed: {
                self.current?.cancel()
                if self.isOver { return }
                if self.attemptsLeft > 0 { self.connect() } else { self.finish(.unreachable) }
            }
        ))
        // A secret and a name are never too long.
        try? channel.send(id: id, request)
    }

    private func finish(_ result: PairResult) {
        isOver = true
        onResult(result)
    }
}
