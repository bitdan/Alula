import AlulaConnection
import AlulaProtocol
import AlulaSync
import CryptoKit
import Foundation
import os

/// A file that the user chose. `isOurs`: a copy that only this app knows, which is deleted once it was taken.
struct FileAtURL: FileSource {
    let url: URL
    var isOurs = false
}

struct DataSource: FileSource {
    let data: Data
}

/// Left free, so that the rest of the device goes on working.
private let reserve: Int64 = 64 * 1024 * 1024
private let pieceSize = 256 * 1024
/// The system takes a while to say how much space is left. Less than `reserve`.
private let askForSpaceEvery: Int64 = 16 * 1024 * 1024

/// Files of one computer on their way, in `folder`. What takes long is done on `work`, which is not the thread of the logic.
@LogicActor
final class TransferFiles: FileStore {
    private let folder: URL
    /// Where the user finds what has arrived.
    private let destination: URL
    private let queue: LogicQueue
    private let work = DispatchQueue(label: "transfers", qos: .userInitiated, attributes: .concurrent)
    /// What is being copied and still wanted. Looked at by `work`.
    private let wanted = OSAllocatedUnfairLock(initialState: Set<String>())

    init(folder: URL, destination: URL, queue: LogicQueue) {
        self.folder = folder
        self.destination = destination
        self.queue = queue
    }

    private enum Kind: String {
        case preview = "jpg"
        case sent = "out"
        case received = "in"
        /// While it is being copied.
        case copying = "new"
    }

    private func file(_ item: String, _ kind: Kind) -> URL {
        folder.appending(path: "\(hiddenName(item)).\(kind.rawValue)")
    }

    private func makeFolder() {
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    }

    func source(of text: String) -> any FileSource {
        DataSource(data: Data(text.utf8))
    }

    func take(_ item: String, from source: any FileSource, most: Int64, name: String, onEnd: @escaping @LogicActor (Taken) -> Void) {
        makeFolder()
        wanted.withLock { _ = $0.insert(item) }
        let preview = file(item, .preview)
        let (copying, copy) = (file(item, .copying), file(item, .sent))
        work.async { [wanted, queue] in
            var taken = copyFile(from: source, to: copying, most: most) { wanted.withLock { $0.contains(item) } }
            if case .ready = taken, (try? FileManager.default.moveItem(at: copying, to: copy)) == nil { taken = .lost(.other) }
            if case .lost = taken { try? FileManager.default.removeItem(at: copying) }
            if let source = source as? FileAtURL, source.isOurs { try? FileManager.default.removeItem(at: source.url) }
            let result = taken
            if case .ready = result, !name.isEmpty, URL(filePath: name).isChatImage || URL(filePath: name).isChatVideo, wanted.withLock({ $0.contains(item) }) {
                Task {
                    await PictureDecoder.shared.saveSentPreview(copy, name: name, to: preview)
                    if !wanted.withLock({ $0.contains(item) }) { try? FileManager.default.removeItem(at: preview) }
                    queue.post { onEnd(result) }
                }
            } else {
                queue.post { onEnd(result) }
            }
        }
    }

    func reader(_ item: String) -> (any FileReader)? {
        guard let handle = try? FileHandle(forReadingFrom: file(item, .sent)) else { return nil }
        return HandleReader(handle)
    }

    func have(_ item: String) -> Int64 {
        let attributes = try? FileManager.default.attributesOfItem(atPath: file(item, .received).path)
        return (attributes?[.size] as? NSNumber)?.int64Value ?? 0
    }

    func writer(_ item: String) -> (any FileWriter)? {
        makeFolder()
        let part = file(item, .received)
        if !FileManager.default.fileExists(atPath: part.path) { FileManager.default.createFile(atPath: part.path, contents: nil) }
        guard let handle = try? FileHandle(forWritingTo: part), (try? handle.seekToEnd()) != nil else { return nil }
        return HandleWriter(handle)
    }

    func hasSpace(_ item: String, size: Int64) -> Bool {
        freeSpace() - (size - have(item)) >= reserve
    }

    func keep(_ item: String, name: String, sha256: String, onEnd: @escaping @LogicActor (Kept) -> Void) {
        let part = file(item, .received)
        work.async { [destination, queue] in
            let kept = publish(part, name: name, sha256: sha256, in: destination)
            try? FileManager.default.removeItem(at: part)
            queue.post { onEnd(kept) }
        }
    }

    func drop(_ item: String, keepPreview: Bool) {
        wanted.withLock { _ = $0.remove(item) }
        if !keepPreview { try? FileManager.default.removeItem(at: file(item, .preview)) }
        // What is still being copied is deleted once that has stopped.
        for kind in [Kind.sent, .received] { try? FileManager.default.removeItem(at: file(item, kind)) }
    }

    func keepOnly(_ items: Set<String>, previews: Set<String>) {
        let names = Set(items.map(hiddenName))
        let retained = Set(previews.map { file($0, .preview).lastPathComponent })
        let files = (try? FileManager.default.contentsOfDirectory(at: folder, includingPropertiesForKeys: nil)) ?? []
        for file in files where !names.contains(file.deletingPathExtension().lastPathComponent) && !retained.contains(file.lastPathComponent) {
            try? FileManager.default.removeItem(at: file)
        }
    }

    func incomingPath(_ item: String) -> String { file(item, .received).path }

    func sentPreview(_ item: String) -> String? {
        let path = file(item, .preview).path
        return FileManager.default.fileExists(atPath: path) ? path : nil
    }

    func destroy() {
        wanted.withLock { $0 = [] }
        try? FileManager.default.removeItem(at: folder)
    }
}

@LogicActor
private final class HandleReader: FileReader {
    private let handle: FileHandle

    init(_ handle: FileHandle) {
        self.handle = handle
    }

    func read(at: Int64, length: Int) -> [UInt8]? {
        guard (try? handle.seek(toOffset: UInt64(at))) != nil, let data = try? handle.read(upToCount: length), data.count == length else { return nil }
        return [UInt8](data)
    }

    func close() {
        try? handle.close()
    }
}

@LogicActor
private final class HandleWriter: FileWriter {
    private let handle: FileHandle

    init(_ handle: FileHandle) {
        self.handle = handle
    }

    func append(_ data: [UInt8]) -> Bool {
        (try? handle.write(contentsOf: data)) != nil
    }

    func close() {
        try? handle.close()
    }
}

// MARK: - What takes long

private func freeSpace() -> Int64 {
    let values = try? URL.applicationSupportDirectory.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey])
    return values?.volumeAvailableCapacityForImportantUsage ?? .max
}

private func copyFile(from source: any FileSource, to: URL, most: Int64, isWanted: () -> Bool) -> Taken {
    if let source = source as? DataSource {
        let data = source.data
        if data.count > most { return .lost(.tooLarge) }
        guard (try? data.write(to: to)) != nil else { return .lost(.noSpace) }
        return .ready(size: Int64(data.count), sha256: hex(SHA256.hash(data: data)))
    }
    guard let source = source as? FileAtURL else { return .lost(.changed) }
    let isScoped = source.url.startAccessingSecurityScopedResource()
    defer { if isScoped { source.url.stopAccessingSecurityScopedResource() } }
    var taken = Taken.lost(.changed)
    // Fetches a file that is only in the cloud so far.
    NSFileCoordinator().coordinate(readingItemAt: source.url, options: .withoutChanges, error: nil) { url in
        taken = copyPieces(from: url, to: to, most: most, isWanted: isWanted)
    }
    return taken
}

private func copyPieces(from: URL, to: URL, most: Int64, isWanted: () -> Bool) -> Taken {
    guard let input = try? FileHandle(forReadingFrom: from) else { return .lost(.changed) }
    defer { try? input.close() }
    guard FileManager.default.createFile(atPath: to.path, contents: nil), let output = try? FileHandle(forWritingTo: to) else { return .lost(.noSpace) }
    defer { try? output.close() }
    var digest = SHA256()
    var size: Int64 = 0
    var problem: TransferLoss?
    let isRead = readPieces(of: input) { piece in
        let mayAsk = size % askForSpaceEvery < Int64(pieceSize)
        size += Int64(piece.count)
        digest.update(data: piece)
        if size > most {
            problem = .tooLarge
        } else if !isWanted() {
            problem = .other
        } else if (mayAsk && freeSpace() < reserve) || (try? output.write(contentsOf: piece)) == nil {
            problem = .noSpace
        }
        return problem == nil
    }
    if let problem { return .lost(problem) }
    return isRead ? .ready(size: size, sha256: hex(digest.finalize())) : .lost(.changed)
}

/// Until the end or until `onPiece` has had enough. False when it could not be read.
private func readPieces(of file: FileHandle, _ onPiece: (Data) -> Bool) -> Bool {
    while true {
        // Without the pool all the pieces would stay in memory until the end.
        let isOver: Bool? = autoreleasepool {
            guard let piece = try? file.read(upToCount: pieceSize) ?? Data() else { return nil }
            return piece.isEmpty || !onPiece(piece)
        }
        guard let isOver else { return false }
        if isOver { return true }
    }
}

/// Checks a file that has arrived, and moves it to a name that nothing else has.
private func publish(_ part: URL, name: String, sha256: String, in destination: URL) -> Kept {
    guard let sum = sum(of: part) else { return .lost(.unwritable) }
    if sum != sha256.lowercased() { return .lost(.mismatch) }
    let manager = FileManager.default
    try? manager.createDirectory(at: destination, withIntermediateDirectories: true)
    let ending = (name as NSString).pathExtension
    let stem = (name as NSString).deletingPathExtension
    for number in 0..<10_000 {
        let place = number == 0 ? name : "\(stem) (\(number))\(ending.isEmpty ? "" : ".\(ending)")"
        let url = destination.appending(path: place)
        if manager.fileExists(atPath: url.path) { continue }
        if (try? manager.moveItem(at: part, to: url)) != nil { return .at(place: place) }
        // Something else may have taken the name just now.
        if !manager.fileExists(atPath: url.path) { break }
    }
    return .lost(.unwritable)
}

private func sum(of file: URL) -> String? {
    guard let input = try? FileHandle(forReadingFrom: file) else { return nil }
    defer { try? input.close() }
    var digest = SHA256()
    let isRead = readPieces(of: input) { piece in
        digest.update(data: piece)
        return true
    }
    return isRead ? hex(digest.finalize()) : nil
}

private func hex(_ digest: SHA256.Digest) -> String {
    digest.map { String(format: "%02x", $0) }.joined()
}
