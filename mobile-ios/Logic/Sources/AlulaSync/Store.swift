import AlulaConnection
import AlulaProtocol

/// Named files in the app's private storage, encrypted by whoever implements this. Nothing here throws:
/// a cache that cannot be written or read is as good as none, the computer has the real copy.
@LogicActor
public protocol Store: AnyObject {
    /// Nil when there is nothing, or nothing readable.
    func read(_ name: String) -> [UInt8]?
    /// Afterwards there is the old or the new content, never half of it.
    func write(_ name: String, _ data: [UInt8])
    func remove(_ name: String)
    /// Deletes the key first: without it nothing that is left behind could be read.
    func destroy()
}

@LogicActor
public protocol Storage: AnyObject {
    /// The key pair of this device, made the first time. May throw when the system's key storage fails.
    func loadDevice() throws -> KeyPair
    /// The store of one computer, or with nil the one for what belongs to none.
    func open(_ computer: String?) -> any Store
    /// The files that go to one computer and come from it.
    func files(_ computer: String) -> any FileStore
}
