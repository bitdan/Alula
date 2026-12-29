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
    case storage
    case tooLong
    /// The computer does not take one of the pictures.
    case imageRefused
    /// This device can no longer read one of the pictures.
    case imageLost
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
    public var images: [LocalImage] = []
    /// The `epoch` of the computer that has all of `images`. It loses them when it restarts.
    public var uploadedTo: String?
}

/// The computer remembers results for at least this long.
private let resultKept: Int64 = 24 * 60 * 60 * 1000

/// What a new connection means for messages without an answer.
func afterReconnect(_ messages: [OutgoingMessage], epoch: String, now: Int64, rejected: Set<String> = []) -> [OutgoingMessage] {
    messages.map { message in
        if message.epoch != nil, rejected.contains(message.id), message.state != .delivered, message.state != .failed {
            var refused = message
            refused.state = .failed
            refused.failure = .refused(.failed)
            return refused
        }
        guard message.epoch != nil, message.state == .sent || message.state == .waiting else { return message }
        var next = message
        // A clock rollback before creation makes the remaining deduplication window unknown.
        let canResend = message.epoch == epoch && message.createdAt >= 0 && message.createdAt <= now
            && now - message.createdAt < resultKept
        next.state = canResend ? .waiting : .unsure
        return next
    }
}

/// The next message to send. Within a session the order is kept: nothing overtakes a message whose
/// pictures are on their way, or wait for those of another one. Other sessions do not wait.
func nextToSend(_ messages: [OutgoingMessage], uploading: String?, epoch: String) -> OutgoingMessage? {
    var blocked: Set<String> = []
    return messages.first { message in
        if message.state != .waiting || blocked.contains(message.sessionKey) { return false }
        let isReady = message.id != uploading && (uploading == nil || !needsUpload(message, epoch: epoch))
        if !isReady { blocked.insert(message.sessionKey) }
        return isReady
    }
}

/// Not when it left before: then the computer had its pictures, and may even have carried it out.
func needsUpload(_ message: OutgoingMessage, epoch: String) -> Bool {
    !message.images.isEmpty && message.uploadedTo != epoch && message.epoch == nil
}
