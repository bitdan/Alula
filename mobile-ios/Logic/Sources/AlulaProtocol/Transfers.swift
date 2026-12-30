// Text and files between this device and the computer, section 12 of the protocol. Apart from the
// conversations: nothing in here reaches an agent.

public enum TransferState: String, Sendable {
    /// Waits for its turn, or was interrupted.
    case waiting
    case moving
    /// Arrived, and checked.
    case done
    case cancelled
    case expired
    case failed
    /// For what this version does not know. It is shown, and left alone.
    case unknown = ""

    /// Never changes again.
    public var isOver: Bool { self == .done || self == .cancelled || self == .expired || self == .failed }
}

/// Why something did not arrive.
public enum TransferLoss: String, Sendable {
    case noSpace = "no_space"
    case noFolder = "no_folder"
    case unwritable
    case tooLarge = "too_large"
    /// The original is gone, or not what it was.
    case changed
    /// What arrived is not what was sent.
    case mismatch
    case other
}

public enum TransferPlace: Equatable, Sendable {
    /// This device.
    case me
    case computer
    /// Also for places this version does not know.
    case device(id: String, name: String)
}

public enum TransferContent: Equatable, Sendable {
    case text(String)
    /// `name` comes from elsewhere, and is not safe as the name of a file.
    case file(name: String, size: Int64, sha256: String)
    /// For what this version does not know.
    case unknown
}

/// One thing that was sent. `id` is given by whoever sends it.
public struct TransferItem: Equatable, Sendable, Identifiable {
    public var id: String
    public var from: TransferPlace
    public var to: TransferPlace
    /// Unix milliseconds.
    public var at: Int64
    public var content: TransferContent
    public var state: TransferState
    /// Only when it failed.
    public var loss: TransferLoss?
    /// How many bytes the receiver has.
    public var have: Int64
    /// When it is given up, unless something happens before.
    public var until: Int64?
    /// Required on received records. Local sends have no sequence until acknowledged.
    public var seq: Int64?
    public var replyTo: String?
    public var asFile: Bool

    public init(
        id: String, from: TransferPlace, to: TransferPlace, at: Int64, content: TransferContent, state: TransferState,
        loss: TransferLoss? = nil, have: Int64 = 0, until: Int64? = nil, seq: Int64? = nil,
        replyTo: String? = nil, asFile: Bool = false
    ) {
        self.id = id
        self.from = from
        self.to = to
        self.at = at
        self.content = content
        self.state = state
        self.loss = loss
        self.have = have
        self.until = until
        self.seq = seq
        self.replyTo = replyTo
        self.asFile = asFile
    }

    public var isIncoming: Bool { from != .me }
}

/// In bytes. `window` is how much of a file may be on its way without an answer.
public struct TransferLimits: Equatable, Sendable {
    public var bytes: Int64
    public var text: Int64
    public var window: Int64

    public init(bytes: Int64, text: Int64, window: Int64) {
        self.bytes = bytes
        self.text = text
        self.window = window
    }
}

/// The newest first.
public struct TransferPage: Equatable, Sendable {
    public var items: [TransferItem]
    public var more: Bool
}

func decodeTransferLimits(_ value: JSONValue?) -> TransferLimits? {
    guard let limits = value.fieldsOrNil else { return nil }
    return TransferLimits(bytes: limits["bytes"].count, text: limits["text"].count, window: limits["window"].count)
}

/// The answer to `transfer.list`.
public func decodeTransferPage(_ data: JSONValue?) -> TransferPage {
    TransferPage(items: data.fields["items"].list.map { decodeTransferItem($0) }, more: data.fields["more"].flag)
}

/// The answer to `transfer.text`, `transfer.offer`, `transfer.cancel` and `transfer.finish`.
public func decodeTransferred(_ data: JSONValue?) -> TransferItem {
    decodeTransferItem(data.fields["item"])
}

public func decodeTransferItem(_ value: JSONValue?) -> TransferItem {
    let item = value.fields
    let state = TransferState(rawValue: item["state"].text) ?? .unknown
    let content: TransferContent = if let text = item["text"].textOrNil {
        .text(text)
    } else if let name = item["name"].textOrNil {
        .file(name: name, size: max(item["size"].count, 0), sha256: item["sha256"].text)
    } else {
        .unknown
    }
    let seq: Int64?
    if case .number(let value) = item["seq"], (1.0...9_007_199_254_740_991.0).contains(value) {
        seq = Int64(exactly: value)
    } else {
        seq = nil
    }
    return TransferItem(
        id: item["item"].text,
        from: decodePlace(item["from"]),
        to: decodePlace(item["to"]),
        at: item["at"].count,
        content: content,
        state: state,
        loss: state == .failed ? TransferLoss(rawValue: item["why"].text) ?? .other : nil,
        have: max(item["have"].count, 0),
        until: item["until"].numberOrNil,
        seq: seq, replyTo: item["replyTo"].textOrNil, asFile: item["asFile"].flag
    )
}

private func decodePlace(_ value: JSONValue?) -> TransferPlace {
    let place = value.fields
    return switch place["kind"].text {
    case "me": .me
    case "computer": .computer
    default: .device(id: place["device"].text, name: place["name"].text)
    }
}
