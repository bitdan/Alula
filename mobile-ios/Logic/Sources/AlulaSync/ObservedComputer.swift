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
    public private(set) var address: String?
    public private(set) var access = Access.read
    public private(set) var isPresent = false
    public private(set) var sessions: [LocalSession] = []
    public private(set) var conversations: [String: ConversationView] = [:]
    public private(set) var drafts: [String: Draft] = [:]
    public private(set) var outbox: [OutgoingMessage] = []
    public private(set) var imageLimits: ImageLimits?
    public private(set) var canSeeArchive = false
    public private(set) var canSeeFiles = false
    public private(set) var canSeeProgress = false
    public private(set) var canFinish = false
    public private(set) var upload: Upload?
    public private(set) var answeredCards: Set<String> = []

    nonisolated init() {}

    func show(_ state: ComputerState) {
        if status != state.status { status = state.status }
        if name != state.name { name = state.name }
        if address != state.address { address = state.address }
        if access != state.access { access = state.access }
        if isPresent != state.isPresent { isPresent = state.isPresent }
        if sessions != state.sessions { sessions = state.sessions }
        if conversations != state.conversations { conversations = state.conversations }
        if drafts != state.drafts { drafts = state.drafts }
        if outbox != state.outbox { outbox = state.outbox }
        if imageLimits != state.imageLimits { imageLimits = state.imageLimits }
        if canSeeArchive != state.canSeeArchive { canSeeArchive = state.canSeeArchive }
        if canSeeFiles != state.canSeeFiles { canSeeFiles = state.canSeeFiles }
        if canSeeProgress != state.canSeeProgress { canSeeProgress = state.canSeeProgress }
        if canFinish != state.canFinish { canFinish = state.canFinish }
        if upload != state.upload { upload = state.upload }
        if answeredCards != state.answeredCards { answeredCards = state.answeredCards }
    }
}

/// Runs `action` on the main thread, in the order of the calls.
func onMain(_ action: @escaping @MainActor @Sendable () -> Void) {
    DispatchQueue.main.async { MainActor.assumeIsolated(action) }
}
