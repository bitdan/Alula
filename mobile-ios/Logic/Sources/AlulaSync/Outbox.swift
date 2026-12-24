import AlulaProtocol

public enum SendState: String, Sendable {
    /// May be sent at any time: it never left this device, or the computer remembers whether it carried it out.
    case waiting
    /// Left this device, no answer yet.
    case sent
    /// The computer has it. Shown until the same message appears in the conversation or the queue.
    case delivered
    case failed
    /// Left this device, and nobody knows any more whether it was carried out.
    case unsure
}

public enum SendFailure: Equatable, Sendable {
    case refused(ErrorCode)
    case sessionGone
    case tooLong
}

public struct OutgoingMessage: Equatable, Sendable {
    /// Also the request's id: the same on every resend, so the computer carries it out once.
    public var id: String
    public var sessionKey: String
    public var text: String
    public var delivery: Delivery
    /// Unix milliseconds.
    public var createdAt: Int64
    public var state = SendState.waiting
    /// The computer's `epoch` when the message left this device. Nil when it never did.
    public var epoch: String?
    public var failure: SendFailure?
}

/// The computer remembers results for at least this long.
private let resultKept: Int64 = 24 * 60 * 60 * 1000

/// What a new connection means for messages without an answer.
func afterReconnect(_ messages: [OutgoingMessage], epoch: String, now: Int64) -> [OutgoingMessage] {
    messages.map { message in
        guard message.epoch != nil, message.state == .sent || message.state == .waiting else { return message }
        var next = message
        let canResend = message.epoch == epoch && now - message.createdAt < resultKept
        next.state = canResend ? .waiting : .unsure
        return next
    }
}
