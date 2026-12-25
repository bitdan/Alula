import AlulaConnection
import AlulaProtocol
import Observation

/// What was found out so far, by address.
public struct DiagnosisState: Equatable, Sendable {
    public enum Check: Equatable, Sendable {
        case checking
        case done(ProbeResult)

        public var result: ProbeResult? {
            if case .done(let result) = self { result } else { nil }
        }
    }

    public var checks: [String: Check] = [:]

    public init() {}

    public var isChecking: Bool { checks.values.contains(.checking) }
}

/// All addresses in one sentence.
public enum Verdict: String, Sendable {
    case checking
    case connected
    /// An address works, and this device is connecting with it.
    case works
    /// An address works, but the computer does not want this device or this version. The status says why.
    case turnedDown = "turned_down"
    // None works.
    case noNetwork = "no_network"
    case refused
    case dropped
    case stranger
    case silent
}

public enum AddressProblem: String, Sendable {
    /// Not an IP address with an optional port.
    case invalid
    /// As many as are kept. One has to go first.
    case tooMany = "too_many"
}

/// The state for the interface: a copy on the main thread, a moment behind `Diagnosis.state`.
@MainActor
@Observable
public final class ObservedDiagnosis {
    public private(set) var state = DiagnosisState()

    nonisolated init() {}

    func show(_ state: DiagnosisState) {
        self.state = state
    }
}

/// Tries the addresses of one computer one by one, for as long as the user looks. Leaves its connection alone.
@LogicActor
public final class Diagnosis {
    private let paired: PairedComputers
    private let id: String
    private var running: [String: any Cancellable] = [:]
    private var isStarted = false
    private var hasReconnected = false

    public nonisolated let observed = ObservedDiagnosis()

    public private(set) var state = DiagnosisState() {
        didSet {
            let state = state
            onMain { [observed] in observed.show(state) }
        }
    }

    public nonisolated init(_ paired: PairedComputers, id: String) {
        self.paired = paired
        self.id = id
    }

    /// From the beginning, also when it is still checking.
    public func start() {
        stop()
        isStarted = true
        state = DiagnosisState()
        hasReconnected = false
        for address in computer?.addresses ?? [] { check(address) }
    }

    /// Nothing is checked any more. What was found out stays.
    public func stop() {
        isStarted = false
        let running = running
        self.running = [:]
        running.values.forEach { $0.cancel() }
        state.checks = state.checks.filter { $0.value != .checking }
    }

    /// To be called when the computer connected or its addresses changed: checks what is new, and what cannot be true any more.
    public func refresh() {
        guard isStarted, let computer else { return }
        let inUse = computer.computer.state.address
        for address in computer.addresses {
            let outcome = state.checks[address]?.result?.outcome
            let isOutdated = address == inUse && outcome != nil && outcome != .works
            if isOutdated || state.checks[address] == nil { check(address) }
        }
    }

    /// Saves what the user wrote and checks it at once. Nil when that went well.
    public func add(_ text: String) -> AddressProblem? {
        guard let computer else { return nil }
        let known = computer.knownAddresses
        guard let address = readWrittenAddress(text, port: usualPort(known, inUse: computer.computer.state.address)) else { return .invalid }
        if known.count >= maxAddresses && !known.contains(where: { $0.address == address }) { return .tooMany }
        paired.changeAddresses(id) { withWritten($0, address) }
        hasReconnected = false
        check(address)
        return nil
    }

    /// The last one stays: without any the computer could never be found again.
    public func remove(_ address: String) {
        if (computer?.addresses.count ?? 0) <= 1 { return }
        paired.changeAddresses(id) { known in known.filter { $0.address != address } }
        running.removeValue(forKey: address)?.cancel()
        state.checks[address] = nil
    }

    private var computer: PairedComputer? { paired.state.computers.first { $0.id == id } }

    private func check(_ address: String) {
        running.removeValue(forKey: address)?.cancel()
        state.checks[address] = .checking
        running[address] = paired.probe(id, address) { [weak self] result in
            guard let self else { return }
            running[address] = nil
            state.checks[address] = .done(result)
            if result.outcome == .works { reconnect() }
        }
    }

    /// Once is enough: connecting tries every address.
    private func reconnect() {
        guard let computer = computer?.computer, !hasReconnected, isWaiting(computer.state.status) else { return }
        hasReconnected = true
        computer.retryNow()
    }
}

/// Whether only the way to the computer is missing. After the others it would be turned down again, or push out another device.
private func isWaiting(_ status: LinkStatus) -> Bool {
    switch status {
    case .connecting, .reconnecting, .noNetwork, .unreachable, .quit, .disabled: true
    case .online, .replaced, .updateApp, .updateComputer, .revoked: false
    }
}

/// The user's word counts for more than where the address came from before.
func withWritten(_ known: [KnownAddress], _ address: String) -> [KnownAddress] {
    var known = known
    if let index = known.firstIndex(where: { $0.address == address }) {
        known[index].source = .user
    } else {
        known.append(KnownAddress(address: address, source: .user))
    }
    return known
}

/// Of the address in use, or of the newest that the computer gave.
public func usualPort(_ known: [KnownAddress], inUse: String?) -> String {
    let address = inUse ?? (known.first { $0.source == .computer } ?? known.first)?.address
    return address.map(portOf) ?? ""
}

public func portOf(_ address: String) -> String {
    address.split(separator: ":").last.map(String.init) ?? ""
}

/// Of several failures the one that says most about the computer: whatever turned a connection down is closer
/// to it than silence.
public func judge(_ state: DiagnosisState, _ status: LinkStatus) -> Verdict {
    let outcomes = state.checks.values.compactMap { $0.result?.outcome }
    if status == .online { return .connected }
    if outcomes.contains(.works) { return isWaiting(status) ? .works : .turnedDown }
    if state.isChecking || outcomes.isEmpty { return .checking }
    if outcomes.contains(.noNetwork) { return .noNetwork }
    if outcomes.contains(.refused) { return .refused }
    if outcomes.contains(.dropped) { return .dropped }
    return outcomes.contains(.stranger) ? .stranger : .silent
}

/// For the user to pass on, the same in every language. Says of the addresses only what kind they are, and
/// nothing about the computer, its keys or its sessions.
public func report(
    _ known: [KnownAddress],
    inUse: String?,
    status: LinkStatus,
    state: DiagnosisState,
    appVersion: String,
    system: String
) -> String {
    let lines = known.enumerated().map { index, one in
        let kind = (one.isTailscale ? "Tailscale" : "LAN") + (one.address.hasPrefix("[") ? " IPv6" : " IPv4")
        var notes = ["port \(portOf(one.address))"]
        if one.source == .user { notes.append("added by hand") }
        if one.isProven { notes.append("worked before") }
        if one.address == inUse { notes.append("in use") }
        let outcome = state.checks[one.address]?.result.map { "\($0.outcome.rawValue), \($0.took) ms" } ?? "not checked"
        return "\(index + 1). \(kind) (\(notes.joined(separator: ", "))): \(outcome)"
    }
    return (["Alula \(appVersion), \(system)", "Connection: \(status.rawValue)"] + lines).joined(separator: "\n")
}
