import AlulaConnection
import AlulaProtocol
import Observation

/// `id` is the computer's public key: the one thing about it that never changes.
public struct PairedComputer: Sendable, Identifiable {
    public let id: String
    public let knownAddresses: [KnownAddress]
    public let computer: Computer

    public var addresses: [String] { knownAddresses.map(\.address) }
}

public struct PairedSettings: Equatable, Sendable {
    /// Stay connected in the background, to notify. Only where the system lets an app do that.
    public var staysConnected = true
    /// Notify when an agent is done as well, not only when it needs the user or failed.
    public var notifiesDone = true
    /// Notify when a file or text from a computer has arrived.
    public var notifiesReceived = true
    public var colors = ColorChoice.system
    public var textSize = TextSize.usual
    public var pictures = PictureLoading.always

    public init() {}
}

/// The names are how these are saved.
public enum ColorChoice: String, CaseIterable, Sendable { case system, light, dark }

public enum TextSize: String, CaseIterable, Sendable { case usual, large, largest }

/// When the pictures of a conversation come by themselves. Otherwise one tap gets each.
public enum PictureLoading: String, CaseIterable, Sendable { case always, wifi, never }

public struct PairedState: Sendable {
    public var isReady = false
    public var computers: [PairedComputer] = []
    public var selectedId: String?
    /// The session last looked at, by computer.
    public var lastSessions: [String: String] = [:]
    /// The name of a computer that has just removed this device, until the user has seen it.
    public var removedBy: String?
    /// The user came for the selected session, from a notice. True until it is in front of them.
    public var isOpening = false
    /// While `isOpening`: it was about something from the computer itself, not about a session.
    public var opensComputer = false
    /// Local read cursor for incoming transfers from each computer.
    public var seenReceived: [String: Int64] = [:]
    public var settings = PairedSettings()

    public init() {}

    public var selected: PairedComputer? { computers.first { $0.id == selectedId } ?? computers.first }
}

/// The state for the interface: a copy on the main thread, a moment behind `PairedComputers.state`.
@MainActor
@Observable
public final class ObservedPairing {
    public private(set) var state = PairedState()

    nonisolated init() {}

    func show(_ state: PairedState) {
        self.state = state
    }
}

/// Hears of every change.
@LogicActor
public protocol PairedWatcher: AnyObject {
    func changed(_ computer: PairedComputer)
    /// No longer paired.
    func removed(_ id: String)
}

private let computersFile = "computers"

/// The computers this device is paired with. Lives as long as the app.
@LogicActor
public final class PairedComputers {
    private let storage: any Storage
    private let tools: any ConnectionTools
    private let platform: Platform
    private let appVersion: String
    private var loaded: (device: KeyPair, store: any Store)?
    private var isForeground = true
    private var isKeptAlive = false
    private var hasNetwork = true

    public weak var watcher: (any PairedWatcher)?

    public nonisolated let observed = ObservedPairing()

    public private(set) var state = PairedState() {
        didSet {
            let state = state
            onMain { [observed] in observed.show(state) }
        }
    }

    public init(storage: any Storage, tools: any ConnectionTools, platform: Platform, appVersion: String) {
        self.storage = storage
        self.tools = tools
        self.platform = platform
        self.appVersion = appVersion
    }

    /// Shows the local copies first and connects after that. Throws when the system's key storage fails; may be tried again.
    public func load() throws {
        if loaded != nil { return }
        let device = try storage.loadDevice()
        let store = storage.open(nil)
        loaded = (device, store)
        let saved = store.readJson(computersFile).fields
        let computers = saved["computers"].list.compactMap { value in
            let computer = JSONValue?(value).fields
            let addresses = decodeKnownAddresses(computer["addresses"])
            return create(device, id: computer["id"].text, name: computer["name"].text, addresses: addresses)
        }
        computers.forEach { $0.computer.restore() }
        var next = state
        next.isReady = true
        next.computers = computers
        next.selectedId = saved["selected"].textOrNil
        next.lastSessions = saved["last_sessions"].fields.mapValues { JSONValue?($0).text }
        next.settings = decodeSettings(saved["settings"].fields)
        let seen = saved["seen_received"].fields
        for one in computers { next.seenReceived[one.id] = one.computer.transfers.restoreSeen(seen[one.id].numberOrNil) }
        state = next
        computers.forEach { $0.computer.start() }
    }

    /// `onResult` is called once, unless cancelled. After success the computer is selected and connected.
    public func pair(
        _ link: PairingLink,
        deviceName: String,
        onResult: @escaping @LogicActor (PairResult) -> Void
    ) -> any Cancellable {
        guard let loaded else { preconditionFailure("Not loaded yet") }
        return pairWith(link, device: loaded.device, name: deviceName, platform: platform, tools: tools) { result in
            if case .paired(_, let channel) = result { self.add(loaded.device, link, channel) }
            onResult(result)
        }
    }

    private func add(_ device: KeyPair, _ link: PairingLink, _ channel: Channel) {
        let id = toBase64Url(link.publicKey)
        let known = state.computers.first { $0.id == id }
        known?.computer.stop()
        let addresses = afterListing(known?.knownAddresses ?? [], reachedAt: channel.address, listed: link.addresses)
        guard let paired = create(device, id: id, name: known?.computer.state.name ?? "", addresses: addresses) else { return }
        paired.computer.restore()
        _ = paired.computer.transfers.restoreSeen(state.seenReceived[id])
        var next = state
        next.computers = state.computers.filter { $0.id != id } + [paired]
        next.selectedId = id
        state = next
        save()
        paired.computer.start(channel)
    }

    /// Deletes everything this device knows about the computer.
    public func forget(_ id: String) {
        guard let paired = state.computers.first(where: { $0.id == id }) else { return }
        var next = state
        next.computers.removeAll { $0.id == id }
        next.lastSessions[id] = nil
        next.seenReceived[id] = nil
        next.selectedId = next.computers.first?.id
        state = next
        paired.computer.destroy()
        watcher?.removed(id)
        save()
    }

    public func select(_ id: String) {
        state.selectedId = id
        save()
    }

    public func rememberSession(_ id: String, _ sessionKey: String) {
        if state.lastSessions[id] == sessionKey { return }
        state.lastSessions[id] = sessionKey
        save()
    }

    /// The user has the chat with the computer in front of them.
    public func markReceivedSeen(_ id: String) {
        guard let paired = state.computers.first(where: { $0.id == id }) else { return }
        let latest = latestReceived(paired)
        if latest <= state.seenReceived[id] ?? 0 { return }
        state.seenReceived[id] = latest
        save()
    }

    /// From a notice. The session may be gone by now; its computer is shown all the same.
    public func openSession(_ id: String, _ sessionKey: String) {
        if !state.computers.contains(where: { $0.id == id }) { return }
        var next = state
        next.selectedId = id
        next.lastSessions[id] = sessionKey
        next.isOpening = true
        next.opensComputer = false
        state = next
        save()
    }

    /// From a notice about something the computer sent.
    public func openComputer(_ id: String) {
        if !state.computers.contains(where: { $0.id == id }) { return }
        var next = state
        next.selectedId = id
        next.isOpening = true
        next.opensComputer = true
        state = next
        save()
    }

    public func sessionOpened() {
        state.isOpening = false
        state.opensComputer = false
    }

    public func changeSettings(_ change: (inout PairedSettings) -> Void) {
        change(&state.settings)
        save()
    }

    public func dismissRemoved() {
        state.removedBy = nil
    }

    public func setForeground(_ isForeground: Bool, keepAlive: Bool = false) {
        self.isForeground = isForeground
        isKeptAlive = keepAlive
        state.computers.forEach { $0.computer.setForeground(isForeground, keepAlive: keepAlive) }
    }

    /// Call on every change, also from one network to another.
    public func setNetwork(_ hasNetwork: Bool) {
        self.hasNetwork = hasNetwork
        state.computers.forEach { $0.computer.setNetwork(hasNetwork) }
    }

    /// Whether the computer answers at `address`. Nil when it is not paired, and `onResult` is never called then.
    func probe(_ id: String, _ address: String, onResult: @escaping @LogicActor (ProbeResult) -> Void) -> (any Cancellable)? {
        guard let computerKey = fromBase64Url(id), let device = loaded?.device else { return nil }
        if !hasNetwork { return tools.after(0) { onResult(ProbeResult(outcome: .noNetwork, took: 0)) } }
        return AlulaConnection.probe(address, computerKey: computerKey, device: device, tools: tools) { [weak self] result in
            var result = result
            // The network may have gone meanwhile. Then it is not the address that failed.
            if self?.hasNetwork == false && result.outcome != .works { result.outcome = .noNetwork }
            onResult(result)
        }
    }

    /// Nil when what was saved is damaged.
    private func create(_ device: KeyPair, id: String, name: String, addresses: [KnownAddress]) -> PairedComputer? {
        guard let computerKey = fromBase64Url(id), computerKey.count == 32 else { return nil }
        let options = LinkOptions(addresses: addresses.map(\.address), computerKey: computerKey, device: device, appVersion: appVersion)
        let computer = Computer(options: options, name: name, store: storage.open(id), files: storage.files(id), tools: tools) { [weak self] in
            guard let self else { return }
            state.removedBy = state.computers.first { $0.id == id }?.computer.state.name ?? name
            forget(id)
        }
        computer.setForeground(isForeground, keepAlive: isKeptAlive)
        computer.setNetwork(hasNetwork)
        computer.onAddresses = { [weak self] change in self?.changeAddresses(id, change) }
        return watched(PairedComputer(id: id, knownAddresses: addresses, computer: computer))
    }

    private func watched(_ paired: PairedComputer) -> PairedComputer {
        let (id, addresses) = (paired.id, paired.knownAddresses)
        paired.computer.onChange = { [weak self, unowned computer = paired.computer] in
            self?.watcher?.changed(PairedComputer(id: id, knownAddresses: addresses, computer: computer))
        }
        return paired
    }

    func changeAddresses(_ id: String, _ change: ([KnownAddress]) -> [KnownAddress]) {
        guard let index = state.computers.firstIndex(where: { $0.id == id }) else { return }
        let paired = state.computers[index]
        let addresses = change(paired.knownAddresses)
        if addresses == paired.knownAddresses { return }
        let changed = watched(PairedComputer(id: id, knownAddresses: addresses, computer: paired.computer))
        changed.computer.setAddresses(changed.addresses)
        state.computers[index] = changed
        save()
    }

    private func save() {
        let computers = state.computers.map { paired in
            record([
                "id": .string(paired.id),
                "name": .string(paired.computer.state.name),
                "addresses": encodeAddresses(paired.knownAddresses),
            ])
        }
        loaded?.store.writeJson(computersFile, record([
            "computers": .array(computers),
            "selected": text(state.selectedId),
            "last_sessions": .object(state.lastSessions.mapValues(JSONValue.string)),
            "seen_received": .object(state.seenReceived.mapValues { .number(Double($0)) }),
            "settings": encodeSettings(state.settings),
        ]))
    }
}

@LogicActor
private func latestReceived(_ paired: PairedComputer) -> Int64 {
    paired.computer.transfers.state.received.map(\.receivedOrder).max() ?? 0
}

private func encodeSettings(_ settings: PairedSettings) -> JSONValue {
    record([
        "stays_connected": .bool(settings.staysConnected),
        "notifies_done": .bool(settings.notifiesDone),
        "notifies_received": .bool(settings.notifiesReceived),
        "colors": .string(settings.colors.rawValue),
        "text_size": .string(settings.textSize.rawValue),
        "pictures": .string(settings.pictures.rawValue),
    ])
}

/// What was never saved is on.
private func decodeSettings(_ saved: [String: JSONValue]) -> PairedSettings {
    var settings = PairedSettings()
    settings.staysConnected = saved["stays_connected"] != .bool(false)
    settings.notifiesDone = saved["notifies_done"] != .bool(false)
    settings.notifiesReceived = saved["notifies_received"] != .bool(false)
    settings.colors = ColorChoice(rawValue: saved["colors"].text) ?? .system
    settings.textSize = TextSize(rawValue: saved["text_size"].text) ?? .usual
    settings.pictures = PictureLoading(rawValue: saved["pictures"].text) ?? .always
    return settings
}
