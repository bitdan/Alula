import Foundation

// What the share extension leaves for the app. The system lets the two share a folder and nothing else, and the
// extension may only run for a moment. So the app does the sending, the next time it is open.

private let group = "group.io.github.bitdan.alula"
private let manifest = "share.json"
/// Longer than anyone takes to choose a computer.
private let abandonedAfter: TimeInterval = 24 * 60 * 60

/// A computer to choose from.
struct ShareTarget: Codable, Equatable, Identifiable, Sendable {
    let id: String
    let name: String
}

struct SharedFile: Codable, Equatable, Sendable {
    /// What it is called in the folder.
    let file: String
    /// What it was called where it comes from. Not safe as the name of a file.
    let name: String
}

/// What was shared at once.
struct SharedContent: Codable, Equatable, Sendable {
    var computer = ""
    var text: String?
    var files: [SharedFile] = []

    var isEmpty: Bool { text == nil && files.isEmpty }
}

/// A place for one `SharedContent` that is still being put together. The app does not look at it before it is sent.
struct SharedParcel: Sendable {
    let folder: URL

    /// `name` is what the user knows it by. Moves the file, and says how to list it.
    func add(_ file: URL, name: String) throws -> SharedFile {
        let place = UUID().uuidString
        try FileManager.default.moveItem(at: file, to: folder.appending(path: place))
        return SharedFile(file: place, name: name)
    }

    func send(_ content: SharedContent) throws {
        try JSONEncoder().encode(content).write(to: folder.appending(path: manifest), options: .atomic)
        let sent = folder.deletingLastPathComponent().appending(path: String(folder.lastPathComponent.dropFirst()))
        try FileManager.default.moveItem(at: folder, to: sent)
    }

    func discard() {
        try? FileManager.default.removeItem(at: folder)
    }
}

struct Inbox: Sendable {
    let folder: URL
    private let targetsFile: URL

    /// Nil when the app was signed without the group.
    init?() {
        guard let shared = FileManager.default.containerURL(forSecurityApplicationGroupIdentifier: group) else { return nil }
        folder = shared.appending(path: "Inbox-v2")
        targetsFile = shared.appending(path: "computers-v2.json")
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        } catch {
            return nil
        }
    }

    // MARK: For the extension

    var targets: [ShareTarget] {
        (try? Data(contentsOf: targetsFile)).flatMap { try? JSONDecoder().decode([ShareTarget].self, from: $0) } ?? []
    }

    func newParcel() throws -> SharedParcel {
        // The dot hides it from the app until all of it is there.
        let folder = folder.appending(path: ".\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return SharedParcel(folder: folder)
    }

    // MARK: For the app

    func offer(_ targets: [ShareTarget]) {
        if targets == self.targets { return }
        try? JSONEncoder().encode(targets).write(to: targetsFile, options: .atomic)
    }

    /// Takes everything out, the oldest first. The files are the caller's from then on, each with the name it had.
    func empty() -> [(content: SharedContent, files: [(url: URL, name: String)])] {
        let manager = FileManager.default
        let keys: [URLResourceKey] = [.creationDateKey]
        let folders = (try? manager.contentsOfDirectory(at: folder, includingPropertiesForKeys: keys)) ?? []
        let dated = folders.map { url in (url: url, date: (try? url.resourceValues(forKeys: Set(keys)).creationDate) ?? .distantPast) }
        var taken: [(content: SharedContent, files: [(url: URL, name: String)])] = []
        for (url, date) in dated.sorted(by: { $0.date < $1.date }) {
            if url.lastPathComponent.hasPrefix(".") {
                if date.timeIntervalSinceNow < -abandonedAfter { try? manager.removeItem(at: url) }
                continue
            }
            let place = manager.temporaryDirectory.appending(path: "shared-\(url.lastPathComponent)")
            // Out of there first, so that nothing is sent twice.
            guard (try? manager.moveItem(at: url, to: place)) != nil else { continue }
            guard let data = try? Data(contentsOf: place.appending(path: manifest)), let content = try? JSONDecoder().decode(SharedContent.self, from: data)
            else {
                try? manager.removeItem(at: place)
                continue
            }
            try? manager.removeItem(at: place.appending(path: manifest))
            taken.append((content, content.files.map { (place.appending(path: $0.file), $0.name) }))
        }
        return taken
    }
}
