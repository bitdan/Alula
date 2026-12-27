import AlulaConnection
import AlulaProtocol

/// What came of asking for a picture.
public enum PictureResult: Equatable, Sendable {
    /// A picture as it was written, never larger than `maxPictureBytes`. Not to be trusted.
    case got([UInt8])
    case missing(PictureLoss)
    /// It is not on this device, and there is no connection to the computer.
    case offline
    /// Worth another try.
    case failed
}

private let indexFile = "pictures"
private let pictureFile = "picture/"

/// All pictures of one computer together.
let pictureSpace = 200 * 1024 * 1024

/// A larger one is not kept, or it would push out too many others.
let largestKept = 16 * 1024 * 1024

/// Pictures of conversations, encrypted like all the rest. The least recently used go first.
@LogicActor
final class PictureCache {
    private let store: any Store
    private let space: Int
    /// The last was used last.
    private var kept: [(name: String, size: Int)] = []

    init(_ store: any Store, space: Int = pictureSpace) {
        self.store = store
        self.space = space
    }

    func restore() {
        kept = store.readJson(indexFile).list.map { one in
            let saved = JSONValue?(one).fields
            return (saved["name"].text, Int(saved["size"].count))
        }
    }

    var used: Int { kept.reduce(0) { $0 + $1.size } }

    func clear() {
        kept.forEach { store.remove(pictureFile + $0.name) }
        kept = []
        save()
    }

    /// Nil when it is not here.
    func read(_ id: String, _ size: PictureSize) -> [UInt8]? {
        let name = name(id, size)
        guard let index = kept.firstIndex(where: { $0.name == name }) else { return nil }
        let one = kept.remove(at: index)
        guard let data = store.read(pictureFile + name) else {
            save()
            return nil
        }
        kept.append(one)
        return data
    }

    func add(_ id: String, _ size: PictureSize, _ data: [UInt8]) {
        if data.count > min(space, largestKept) { return }
        let name = name(id, size)
        kept.removeAll { $0.name == name }
        kept.append((name, data.count))
        var used = used
        while used > space {
            let oldest = kept.removeFirst()
            store.remove(pictureFile + oldest.name)
            used -= oldest.size
        }
        // Listed first: if the app dies in between, the file can still be found and deleted.
        save()
        store.write(pictureFile + name, data)
    }

    private func save() {
        store.writeJson(indexFile, .array(kept.map { record(["name": .string($0.name), "size": .number(Double($0.size))]) }))
    }

    private func name(_ id: String, _ size: PictureSize) -> String {
        "\(id)/\(size.rawValue)"
    }
}
