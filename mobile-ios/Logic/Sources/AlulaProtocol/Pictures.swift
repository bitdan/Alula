// The pictures of a question. Their content comes on a connection of its own.

/// Nobody sends a larger one.
public let maxPictureBytes: Int64 = 32 * 1024 * 1024

/// A picture that the computer has. `id` is the SHA-256 of it, so the same picture has the same one everywhere.
public struct Picture: Hashable, Sendable {
    public var id: String
    /// As it is seen.
    public var width: Int
    public var height: Int
    public var bytes: Int64

    public init(id: String, width: Int, height: Int, bytes: Int64) {
        self.id = id
        self.width = width
        self.height = height
        self.bytes = bytes
    }
}

/// The name that a picture has everywhere.
public func pictureId(_ data: [UInt8]) -> String {
    sha256(data).map { byte in (byte < 16 ? "0" : "") + String(byte, radix: 16) }.joined()
}

public enum EntryImage: Equatable, Sendable {
    case here(Picture)
    /// The computer is still preparing it, and sends the entry again after that. The size is nil when not known yet.
    case coming(width: Int?, height: Int?)
    case missing(PictureLoss)
}

/// Why a picture cannot be shown.
public enum PictureLoss: String, Sendable {
    /// Deleted from the computer after some time.
    case gone
    /// Too large or damaged. Also stands for every reason this version does not know.
    case broken
}

public enum PictureSize: String, Sendable {
    case thumb
    case full
}

/// The answer to `media.get`. After `follows` that many bytes come.
public enum PictureAnswer: Equatable, Sendable {
    case follows(bytes: Int64)
    case missing(PictureLoss)
}

public func decodeEntryImage(_ value: JSONValue?) -> EntryImage {
    let image = value.fields
    let width = image["width"].numberOrNil.map { Int($0) }
    let height = image["height"].numberOrNil.map { Int($0) }
    if let id = image["image"].textOrNil {
        return .here(Picture(id: id, width: width ?? 0, height: height ?? 0, bytes: image["bytes"].count))
    }
    if let why = image["why"].textOrNil { return .missing(PictureLoss(rawValue: why) ?? .broken) }
    return .coming(width: width, height: height)
}

public func decodePictureAnswer(_ data: JSONValue?) -> PictureAnswer {
    let answer = data.fields
    if let why = answer["why"].textOrNil { return .missing(PictureLoss(rawValue: why) ?? .broken) }
    return .follows(bytes: answer["bytes"].count)
}
