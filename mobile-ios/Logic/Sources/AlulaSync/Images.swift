import AlulaConnection
import AlulaProtocol

/// A picture ready to be sent. The picture itself is kept apart until the message has arrived.
public struct LocalImage: Equatable, Sendable, Identifiable {
    /// Also names it to the computer.
    public var id: String
    /// Bytes of the JPEG.
    public var size: Int
    /// A small copy as a JPEG in base64, to show without reading the picture back.
    public var thumbnail: String
    /// The way the computer will list it once the message has arrived.
    public var picture: Picture
}

/// A picture made small enough and without anything the camera wrote into it, both as a JPEG.
public struct PreparedImage: Sendable {
    public var data: [UInt8]
    public var thumbnail: [UInt8]
    public var width: Int
    public var height: Int

    public init(data: [UInt8], thumbnail: [UInt8], width: Int, height: Int) {
        self.data = data
        self.thumbnail = thumbnail
        self.width = width
        self.height = height
    }
}

private let indexFile = "images"
private let imageFile = "image/"

/// The pictures of drafts and of messages still to be sent.
@LogicActor
final class ImageStore {
    private let store: any Store
    private var kept: [String] = []

    init(_ store: any Store) {
        self.store = store
    }

    func restore() {
        kept = store.readJson(indexFile).list.map { JSONValue?($0).text }
    }

    /// False when it could not be written.
    func add(_ id: String, _ data: [UInt8]) -> Bool {
        kept.append(id)
        // Listed first: if the app dies in between, the file can still be found and deleted.
        saveIndex()
        store.write(imageFile + id, data)
        return read(id)?.count == data.count
    }

    /// Nil when it is gone or cannot be read.
    func read(_ id: String) -> [UInt8]? {
        store.read(imageFile + id)
    }

    /// Deletes all but these.
    func keepOnly(_ used: Set<String>) {
        let unused = kept.filter { !used.contains($0) }
        if unused.isEmpty { return }
        unused.forEach { store.remove(imageFile + $0) }
        kept.removeAll { !used.contains($0) }
        saveIndex()
    }

    private func saveIndex() {
        if kept.isEmpty { store.remove(indexFile) } else { store.writeJson(indexFile, .array(kept.map(JSONValue.string))) }
    }
}

/// Small enough for one encrypted segment.
private let chunkSize = 30 * 1024

/// Chunks on their way at once. More would be faster over a slow relay, but a "stop" has to wait behind them.
private let chunksInFlight = 4

/// How often the computer may ask to go back before something must be wrong.
private let maxRewinds = 5

enum UploadEnd: Equatable {
    case done
    case cancelled
    /// The connection broke. The next upload goes on where this one stopped.
    case interrupted
    case refused(ErrorCode)
}

/// Sends a picture in chunks and goes on from what the computer already has.
@LogicActor
final class ImageUpload {
    private final class Chunk {
        let end: Int
        var reply: Reply?

        init(end: Int) {
            self.end = end
        }
    }

    private let id: String
    private let data: [UInt8]
    private let request: (RemoteOperation, @escaping @LogicActor (Reply) -> Void) -> Void
    private let isCancelled: () -> Bool
    private let onProgress: (Int) -> Void
    private let onEnd: (UploadEnd) -> Void

    private var chunks: [Chunk] = []
    private var next = 0
    private var isFirst = true
    private var isOver = false
    private var rewinds = 0
    /// Where to go on once everything on its way was answered: the computer ignores that.
    private var rewindTo: Int?

    init(
        id: String,
        data: [UInt8],
        request: @escaping (RemoteOperation, @escaping @LogicActor (Reply) -> Void) -> Void,
        isCancelled: @escaping () -> Bool,
        onProgress: @escaping (Int) -> Void,
        onEnd: @escaping (UploadEnd) -> Void
    ) {
        self.id = id
        self.data = data
        self.request = request
        self.isCancelled = isCancelled
        self.onProgress = onProgress
        self.onEnd = onEnd
    }

    /// The first chunk alone: its answer tells where to go on.
    func start() {
        send()
    }

    private func send() {
        let at = next
        let chunk = Chunk(end: min(at + chunkSize, data.count))
        next = chunk.end
        chunks.append(chunk)
        // Held by the requests on their way, and by nothing else.
        request(.imagePut(image: id, size: data.count, at: at, data: Array(data[at..<chunk.end]))) { reply in
            chunk.reply = reply
            self.work()
        }
    }

    private func fill() {
        while !isOver, chunks.count < chunksInFlight, next < data.count { send() }
    }

    private func work() {
        while !isOver, let chunk = chunks.first, let reply = chunk.reply {
            chunks.removeFirst()
            if isCancelled() { return end(.cancelled) }
            if case .lost = reply { return end(.interrupted) }
            if let at = rewindTo {
                if chunks.isEmpty { goOn(from: at) }
                continue
            }
            switch reply {
            case .success(let data): took(chunk, have: decodeHave(data))
            case .failure(let error): end(.refused(error.code))
            case .tooLong, .lost: end(.refused(.badRequest))
            }
        }
    }

    private func took(_ chunk: Chunk, have: Int64) {
        guard have >= 0, have <= data.count else { return end(.refused(.failed)) }
        let have = Int(have)
        onProgress(have)
        if have == data.count { return end(.done) }
        if !isFirst, have >= chunk.end { return fill() }
        if !isFirst { rewinds += 1 }
        if rewinds > maxRewinds { return end(.refused(.failed)) }
        isFirst = false
        if chunks.isEmpty { goOn(from: have) } else { rewindTo = have }
    }

    private func goOn(from at: Int) {
        rewindTo = nil
        next = at
        fill()
    }

    private func end(_ end: UploadEnd) {
        isOver = true
        onEnd(end)
    }
}
