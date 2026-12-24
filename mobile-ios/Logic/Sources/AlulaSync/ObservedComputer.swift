import AlulaConnection
import AlulaProtocol
import Dispatch
import Observation

/// A computer's state for the interface: a copy on the main thread, a moment behind `Computer.state`.
/// One property for each part, so that a view is only drawn again for what it shows.
@MainActor
@Observable
public final class ObservedComputer {
    public private(set) var status = LinkStatus.connecting
    public private(set) var name = ""
    public private(set) var access = Access.read
    public private(set) var isPresent = false
    public private(set) var sessions: [LocalSession] = []
    public private(set) var conversations: [String: ConversationView] = [:]
    public private(set) var drafts: [String: String] = [:]
    public private(set) var outbox: [OutgoingMessage] = []

    nonisolated init() {}

    func show(_ state: ComputerState) {
        if status != state.status { status = state.status }
        if name != state.name { name = state.name }
        if access != state.access { access = state.access }
        if isPresent != state.isPresent { isPresent = state.isPresent }
        if sessions != state.sessions { sessions = state.sessions }
        if conversations != state.conversations { conversations = state.conversations }
        if drafts != state.drafts { drafts = state.drafts }
        if outbox != state.outbox { outbox = state.outbox }
    }
}

/// Runs `action` on the main thread, in the order of the calls.
func onMain(_ action: @escaping @MainActor @Sendable () -> Void) {
    DispatchQueue.main.async { MainActor.assumeIsolated(action) }
}
