import AlulaConnection
import AlulaProtocol
import AlulaSync
import CryptoKit
import Foundation

private let keyLength = 32

/// Everything the app keeps, encrypted, in one folder. Each computer has a folder in it and a key of its
/// own in the Keychain, so that forgetting a computer needs no more than deleting its key.
@LogicActor
final class SealedStorage: Storage {
    private let folder: URL
    private let keychain: Keychain
    /// Too large to be encrypted as a whole, and only here until they have arrived. By a name for the computer.
    private let transfers: @LogicActor (_ name: String) -> any FileStore

    init(folder: URL, keychain: Keychain, transfers: @escaping @LogicActor (_ name: String) -> any FileStore) {
        self.folder = folder
        self.keychain = keychain
        self.transfers = transfers
        // The Keychain outlives the app. Keys of an earlier installation must not come back.
        if !FileManager.default.fileExists(atPath: folder.path) {
            keychain.remove(nil)
            try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        }
        keepOutOfBackup(folder)
    }

    func loadDevice() throws -> KeyPair {
        try KeyPair(privateKey: loadKey("device", keychain))
    }

    func files(_ computer: String) -> any FileStore {
        transfers(hiddenName(computer))
    }

    func open(_ computer: String?) -> any Store {
        let name = computer.map(hiddenName) ?? "app"
        return SealedStore(folder: folder.appending(path: name), keyName: "store/\(name)", keychain: keychain)
    }
}

/// Makes a new one when there is none.
private func loadKey(_ name: String, _ keychain: Keychain) throws(KeychainError) -> [UInt8] {
    if let key = try keychain.read(name), key.count == keyLength { return key }
    let key = SymmetricKey(size: .bits256).withUnsafeBytes { [UInt8]($0) }
    try keychain.write(name, key)
    return key
}

@LogicActor
private final class SealedStore: Store {
    private let folder: URL
    private let keyName: String
    private let keychain: Keychain
    private var known: SymmetricKey?

    init(folder: URL, keyName: String, keychain: Keychain) {
        self.folder = folder
        self.keyName = keyName
        self.keychain = keychain
    }

    /// Nil when the Keychain does not work now: then nothing is kept, which is no reason to stop.
    private var key: SymmetricKey? {
        if known == nil { known = (try? loadKey(keyName, keychain)).map { SymmetricKey(data: $0) } }
        return known
    }

    // Bound to the name, so that one file cannot be passed off as another.

    func read(_ name: String) -> [UInt8]? {
        guard let sealed = try? Data(contentsOf: file(name)), let key, let box = try? AES.GCM.SealedBox(combined: sealed) else { return nil }
        return (try? AES.GCM.open(box, using: key, authenticating: Data(name.utf8))).map { [UInt8]($0) }
    }

    func write(_ name: String, _ data: [UInt8]) {
        guard let key, let sealed = try? AES.GCM.seal(data, using: key, authenticating: Data(name.utf8)).combined else { return }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        try? sealed.write(to: file(name), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
    }

    func remove(_ name: String) {
        try? FileManager.default.removeItem(at: file(name))
    }

    func destroy() {
        known = nil
        keychain.remove(keyName)
        try? FileManager.default.removeItem(at: folder)
    }

    private func file(_ name: String) -> URL {
        folder.appending(path: hiddenName(name))
    }
}

func keepOutOfBackup(_ folder: URL) {
    var folder = folder
    var values = URLResourceValues()
    values.isExcludedFromBackup = true
    try? folder.setResourceValues(values)
}

/// Names may have characters that a file cannot, and say what is in it.
func hiddenName(_ text: String) -> String {
    SHA256.hash(data: Data(text.utf8)).prefix(16).map { String(format: "%02x", $0) }.joined()
}
