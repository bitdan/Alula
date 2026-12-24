import AlulaConnection
import AlulaProtocol

/// `key` stays the same when the computer restarts and gives the session a new id.
public struct LocalSession: Equatable, Sendable, Identifiable {
    public var key: String
    public var session: Session
    /// No longer on the computer. Listed only while something typed here was not sent.
    public var isGone = false

    public var id: String { key }
}

public enum ViewState: String, Sendable {
    case cached
    case opening
    /// The computer has confirmed the copy on this connection.
    case current
    case missing
}

public struct ConversationView: Equatable, Sendable {
    public var conversation: Conversation?
    public var state = ViewState.cached
    public var isLoadingEarlier = false
}

public struct ComputerState: Equatable, Sendable {
    public var status = LinkStatus.connecting
    public var name = ""
    public var access = Access.read
    /// Someone is using Alula on the computer, so this device need not call for attention.
    public var isPresent = false
    public var sessions: [LocalSession] = []
    /// By session key, like `drafts`.
    public var conversations: [String: ConversationView] = [:]
    /// What was typed but not sent.
    public var drafts: [String: String] = [:]
    public var outbox: [OutgoingMessage] = []
}

public enum ActionResult: Equatable, Sendable {
    case done
    /// Nothing was sent.
    case offline
    /// Sent, but nobody knows whether it was carried out.
    case lost
    case refused(ErrorCode)
}

private struct PendingAction {
    let id: String
    let sessionKey: String
    let operation: @Sendable (String) -> RemoteOperation
    let epoch: String
    let startedAt: Int64
    let onResult: @LogicActor (ActionResult) -> Void
}

private let cachedEntries = 50
private let saveDelay: Int64 = 1500

/// Resending an old "stop" could stop a later answer, so an action is given up after this long.
private let actionResentWithin: Int64 = 30000

private let computerFile = "computer"
private let outboxFile = "outbox"
private let draftsFile = "drafts"
private let conversationFile = "conversation/"

/// Everything this app knows about one paired computer, kept in step with it.
@LogicActor
public final class Computer {
    private let store: any Store
    private let tools: any ConnectionTools
    /// The computer has removed this device. Everything about it must be deleted.
    private let onRevoked: @LogicActor () -> Void
    private let link: Link
    private var epoch = ""
    private var openSessions: [String] = []
    private var actions: [PendingAction] = []
    private var saveTimers: [String: any Cancellable] = [:]
    private var isDestroyed = false
    private var isShowing = false

    public nonisolated let observed = ObservedComputer()

    public private(set) var state = ComputerState() {
        didSet { show() }
    }

    public init(
        options: LinkOptions,
        name: String,
        store: any Store,
        tools: any ConnectionTools,
        onRevoked: @escaping @LogicActor () -> Void
    ) {
        self.store = store
        self.tools = tools
        self.onRevoked = onRevoked
        link = Link(options: options, tools: tools)
        state.name = name
        link.listen(self)
        show()
    }

    /// Many changes in a row reach the interface as one.
    private func show() {
        if isShowing { return }
        isShowing = true
        Task { @LogicActor in
            isShowing = false
            let state = state
            onMain { [observed] in observed.show(state) }
        }
    }

    /// Shows what this device remembers. Call before `start`.
    public func restore() {
        if let value = store.readJson(computerFile) {
            let saved = decodeComputer(value)
            epoch = saved.epoch
            state.name = saved.name
            state.access = saved.access
            state.sessions = saved.sessions
        }
        state.outbox = decodeOutbox(store.readJson(outboxFile)).filter { $0.state != .delivered }
        state.drafts = decodeDrafts(store.readJson(draftsFile))
    }

    /// `channel` is a connection that pairing already opened.
    public func start(_ channel: Channel? = nil) {
        link.start(channel)
    }

    public func stop() {
        link.stop()
        saveAll()
    }

    /// Stops for good and deletes the local copy.
    public func destroy() {
        isDestroyed = true
        link.stop()
        saveTimers.values.forEach { $0.cancel() }
        saveTimers = [:]
        actions.forEach { finishAction($0.id, .lost) }
        openSessions = []
        state.sessions = []
        state.conversations = [:]
        state.drafts = [:]
        state.outbox = []
        store.destroy()
    }

    public func retryNow() {
        link.retryNow()
    }

    public func setForeground(_ isForeground: Bool, keepAlive: Bool = false) {
        // The system may end the app at any time from now on.
        if !isForeground { saveAll() }
        link.setForeground(isForeground, keepAlive: keepAlive)
    }

    public func setNetwork(_ hasNetwork: Bool) {
        link.setNetwork(hasNetwork)
    }

    // MARK: Conversations

    /// Keeps a conversation in step until `closeSession`. Works offline, from the local copy.
    public func openSession(_ key: String) {
        if !openSessions.contains(key) { openSessions.append(key) }
        if view(key).conversation == nil {
            let cached = store.readJson(conversationFile + key).map { decodeConversation($0) }
            changeView(key) { $0.conversation = cached }
        }
        requestOpen(key)
    }

    public func closeSession(_ key: String) {
        openSessions.removeAll { $0 == key }
        if isOnline, let session = session(key) { link.request(.sessionClose(session: session.id)) }
        if view(key).state != .missing {
            changeView(key) {
                $0.state = .cached
                $0.isLoadingEarlier = false
            }
        }
        dropEmptyGone()
    }

    public func loadEarlier(_ key: String) {
        let view = view(key)
        guard let conversation = view.conversation, let session = session(key), let before = conversation.entries.first?.id,
              conversation.more, view.state == .current, !view.isLoadingEarlier
        else { return }
        changeView(key) { $0.isLoadingEarlier = true }
        link.request(.sessionBefore(session: session.id, gen: conversation.gen, before: before)) { [weak self] reply in
            self?.changeView(key) { view in
                view.isLoadingEarlier = false
                guard case .success(let data) = reply else { return }
                view.conversation = view.conversation.map { applyEarlier($0, gen: conversation.gen, decodeEarlier(data)) }
            }
            if reply.isNotFound { self?.requestOpen(key) }
        }
    }

    /// The whole of an entry that was cut, or nil. Kept apart: later additions continue the cut one.
    public func fetchEntry(_ key: String, _ entry: String, onResult: @escaping @LogicActor (Entry?) -> Void) {
        guard let conversation = view(key).conversation, let session = session(key) else { return onResult(nil) }
        link.request(.entryGet(session: session.id, gen: conversation.gen, entry: entry)) { [weak self] reply in
            if case .success(let data) = reply { onResult(decodeFullEntry(data)) } else { onResult(nil) }
            if reply.isNotFound { self?.requestOpen(key) }
        }
    }

    // MARK: Messages

    public func setDraft(_ key: String, _ text: String) {
        if isDestroyed { return }
        state.drafts[key] = text.isEmpty ? nil : text
        saveSoon(draftsFile)
        if text.isEmpty { dropEmptyGone() }
    }

    public func sendMessage(_ key: String, _ text: String, _ delivery: Delivery = .queue) {
        if isDestroyed { return }
        state.outbox.append(OutgoingMessage(id: tools.createId(), sessionKey: key, text: text, delivery: delivery, createdAt: tools.now()))
        saveNow(outboxFile)
        flushOutbox()
    }

    /// Trying again is a new message with a new id: the old one was answered, or may have arrived.
    public func retryMessage(_ id: String) {
        guard let message = state.outbox.first(where: { $0.id == id }), message.state == .failed || message.state == .unsure else { return }
        state.outbox.removeAll { $0.id == id }
        sendMessage(message.sessionKey, message.text, message.delivery)
    }

    public func discardMessage(_ id: String) {
        state.outbox.removeAll { $0.id == id }
        saveNow(outboxFile)
        dropEmptyGone()
    }

    // MARK: Actions. Not kept while offline: a stop is meant for now, not for later.

    public func stopTurn(_ key: String, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }) {
        act(key, onResult) { .turnStop(session: $0) }
    }

    public func sendNextQueued(_ key: String, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }) {
        act(key, onResult) { .queueNext(session: $0) }
    }

    public func markSeen(_ key: String) {
        act(key, { _ in }) { .sessionSeen(session: $0) }
    }

    // MARK: Internals

    private var isOnline: Bool { state.status == .online }

    private func session(_ key: String) -> Session? {
        state.sessions.first { $0.key == key && !$0.isGone }?.session
    }

    private func view(_ key: String) -> ConversationView {
        state.conversations[key] ?? ConversationView()
    }

    private func changeView(_ key: String, _ change: (inout ConversationView) -> Void) {
        if isDestroyed { return }
        change(&state.conversations[key, default: ConversationView()])
    }

    private func greeted(_ hello: Hello) {
        let isSameRun = hello.epoch == epoch
        let previous = state.sessions
        let sessions = hello.sessions.map { session in
            let known = previous.first {
                (isSameRun && !$0.isGone && $0.session.id == session.id) || isSameRecord($0.session, session)
            }
            return LocalSession(key: known?.key ?? newKey(session, epoch: hello.epoch), session: session)
        }
        epoch = hello.epoch
        let kept = Set(sessions.map(\.key))
        let left = previous.filter { !kept.contains($0.key) }
        // Online first: opening and sending below depend on it.
        var next = state
        next.status = .online
        if !hello.computer.name.isEmpty { next.name = hello.computer.name }
        next.access = hello.access
        next.isPresent = hello.present
        next.sessions = sessions + withUnsent(left)
        for key in next.conversations.keys {
            next.conversations[key]?.state = .cached
            next.conversations[key]?.isLoadingEarlier = false
        }
        next.outbox = afterReconnect(state.outbox, epoch: hello.epoch, now: tools.now())
        state = next
        forget(left)
        confirmQueued(sessions)
        saveNow(computerFile)
        saveNow(outboxFile)
        openSessions.forEach(requestOpen)
        resendActions()
        flushOutbox()
    }

    private func sessionsChanged(_ changed: [Session], _ removed: [String]) {
        var incoming = changed
        func take(_ matches: (Session) -> Bool) -> Session? {
            incoming.firstIndex(where: matches).map { incoming.remove(at: $0) }
        }
        var sessions: [LocalSession] = []
        var left: [LocalSession] = []
        var renumbered: [String] = []
        for known in state.sessions {
            if !known.isGone && !removed.contains(known.session.id) {
                let next = take { $0.id == known.session.id }
                sessions.append(LocalSession(key: known.key, session: next ?? known.session))
            } else if let same = take({ isSameRecord(known.session, $0) }) {
                // Opened on the computer, a session out of its history comes back under another id.
                renumbered.append(known.key)
                sessions.append(LocalSession(key: known.key, session: same))
            } else {
                left.append(known)
            }
        }
        sessions += incoming.map { LocalSession(key: newKey($0, epoch: epoch), session: $0) }
        state.sessions = sessions + withUnsent(left)
        confirmQueued(sessions)
        forget(left)
        renumbered.filter(openSessions.contains).forEach(requestOpen)
        saveSoon(computerFile)
    }

    private func hasUnsent(_ key: String) -> Bool {
        state.drafts[key] != nil || state.outbox.contains { $0.sessionKey == key && $0.state != .delivered }
    }

    /// What stays listed of sessions that left the computer: the ones with something unsent.
    private func withUnsent(_ left: [LocalSession]) -> [LocalSession] {
        left.filter { hasUnsent($0.key) }.map { local in
            var gone = local
            gone.isGone = true
            gone.session.state = .idle
            gone.session.since = nil
            gone.session.cards = []
            gone.session.queue = []
            gone.session.held = false
            return gone
        }
    }

    private func dropEmptyGone() {
        let empty = state.sessions.filter { $0.isGone && !hasUnsent($0.key) && !openSessions.contains($0.key) }
        if empty.isEmpty { return }
        state.sessions.removeAll { session in empty.contains { $0.key == session.key } }
        forget(empty)
        saveSoon(computerFile)
    }

    /// Deletes the local copy of sessions that left the computer, except where something is unsent.
    private func forget(_ left: [LocalSession]) {
        let keys = left.map(\.key).filter { !hasUnsent($0) }
        if keys.isEmpty { return }
        for key in keys {
            saveTimers.removeValue(forKey: conversationFile + key)?.cancel()
            store.remove(conversationFile + key)
            if openSessions.contains(key) { changeView(key) { $0.state = .missing } } else { state.conversations[key] = nil }
        }
        // What is left in the outbox was delivered.
        state.outbox.removeAll { keys.contains($0.sessionKey) && !openSessions.contains($0.sessionKey) }
        saveSoon(outboxFile)
    }

    private func requestOpen(_ key: String) {
        guard isOnline, let session = session(key), openSessions.contains(key) else { return }
        let known = view(key).conversation.map { KnownEntries(gen: $0.gen, rev: $0.rev) }
        // Those the computer already had when it was asked are covered by its answer.
        let covered = Set(state.outbox.filter { $0.sessionKey == key && $0.state == .delivered }.map(\.id))
        changeView(key) { $0.state = .opening }
        link.request(.sessionOpen(session: session.id, known: known)) { [weak self] reply in
            guard let self, openSessions.contains(key) else { return }
            switch reply {
            case .success(let data):
                opened(key, decodeEntries(data), covered: covered)
            case .failure:
                changeView(key) { $0.state = reply.isNotFound ? .missing : .cached }
            case .lost, .tooLong:
                break
            }
        }
    }

    private func opened(_ key: String, _ update: EntriesUpdate, covered: Set<String>) {
        if let opened = applyOpened(view(key).conversation, update) {
            changeView(key) { $0.state = .current }
            confirm(covered)
            conversationChanged(key, opened, update.entries)
            return
        }
        // Without a copy the answer is always the whole end, unless the computer is broken.
        let hadCopy = view(key).conversation != nil
        changeView(key) {
            $0.conversation = nil
            $0.state = .cached
        }
        if hadCopy { requestOpen(key) }
    }

    private func conversationChanged(_ key: String, _ conversation: Conversation, _ changed: [Entry]) {
        changeView(key) { $0.conversation = conversation }
        confirm(Set(changed.compactMap(\.sent)))
        saveSoon(conversationFile + key)
    }

    private func confirmQueued(_ sessions: [LocalSession]) {
        confirm(Set(sessions.flatMap { $0.session.queue.compactMap(\.sent) }))
    }

    /// The computer's own copy of these messages is there, so they no longer need showing.
    private func confirm(_ ids: Set<String>) {
        if !state.outbox.contains(where: { ids.contains($0.id) }) { return }
        state.outbox.removeAll { ids.contains($0.id) }
        saveNow(outboxFile)
    }

    private func flushOutbox() {
        while isOnline, let message = state.outbox.first(where: { $0.state == .waiting }) {
            guard let session = session(message.sessionKey) else {
                fail(message.id, .sessionGone)
                continue
            }
            // Saved as sent before it is sent: if the app dies in between, it must not go out twice.
            changeMessage(message.id) {
                $0.state = .sent
                $0.epoch = epoch
            }
            deliver(message, session.id)
        }
    }

    private func deliver(_ message: OutgoingMessage, _ session: String) {
        link.request(.messageSend(session: session, text: message.text, delivery: message.delivery), id: message.id) { [weak self] reply in
            switch reply {
            case .success: self?.changeMessage(message.id) { $0.state = .delivered }
            case .failure(let error): self?.fail(message.id, .refused(error.code))
            case .tooLong: self?.fail(message.id, .tooLong)
            // It stays as sent, and the next greeting decides what to do with it.
            case .lost: break
            }
        }
    }

    private func fail(_ id: String, _ failure: SendFailure) {
        changeMessage(id) {
            $0.state = .failed
            $0.failure = failure
        }
    }

    private func changeMessage(_ id: String, _ change: (inout OutgoingMessage) -> Void) {
        if let index = state.outbox.firstIndex(where: { $0.id == id }) { change(&state.outbox[index]) }
        saveNow(outboxFile)
    }

    private func act(
        _ key: String,
        _ onResult: @escaping @LogicActor (ActionResult) -> Void,
        _ operation: @escaping @Sendable (String) -> RemoteOperation
    ) {
        guard isOnline else { return onResult(.offline) }
        let action = PendingAction(
            id: tools.createId(), sessionKey: key, operation: operation, epoch: epoch, startedAt: tools.uptime(), onResult: onResult
        )
        actions.append(action)
        sendAction(action)
    }

    private func sendAction(_ action: PendingAction) {
        guard let session = session(action.sessionKey) else { return finishAction(action.id, .refused(.notFound)) }
        link.request(action.operation(session.id), id: action.id) { [weak self] reply in
            guard let self else { return }
            switch reply {
            case .success: finishAction(action.id, .done)
            case .failure(let error): finishAction(action.id, .refused(error.code))
            case .tooLong: finishAction(action.id, .refused(.badRequest))
            case .lost: _ = tools.after(actionResentWithin) { [weak self] in self?.finishAction(action.id, .lost) }
            }
        }
    }

    private func resendActions() {
        for action in actions {
            let isRecent = tools.uptime() - action.startedAt < actionResentWithin
            if action.epoch == epoch && isRecent { sendAction(action) } else { finishAction(action.id, .lost) }
        }
    }

    private func finishAction(_ id: String, _ result: ActionResult) {
        guard let index = actions.firstIndex(where: { $0.id == id }) else { return }
        actions.remove(at: index).onResult(result)
    }

    // MARK: Saving

    /// What waits to be saved.
    public func saveAll() {
        Array(saveTimers.keys).forEach(saveNow)
    }

    private func saveSoon(_ name: String) {
        if isDestroyed || saveTimers[name] != nil { return }
        saveTimers[name] = tools.after(saveDelay) { [weak self] in self?.saveNow(name) }
    }

    private func saveNow(_ name: String) {
        saveTimers.removeValue(forKey: name)?.cancel()
        if isDestroyed { return }
        switch name {
        case computerFile: store.writeJson(name, encodeComputer(epoch: epoch, state))
        case outboxFile: store.writeJson(name, encodeOutbox(state.outbox))
        case draftsFile: store.writeJson(name, encodeDrafts(state.drafts))
        default:
            guard let conversation = view(String(name.dropFirst(conversationFile.count))).conversation else { return }
            store.writeJson(name, encodeConversation(trim(conversation, count: cachedEntries)))
        }
    }
}

extension Computer: LinkEvents {
    public func online(_ hello: Hello) {
        greeted(hello)
    }

    public func offline(_ status: LinkStatus) {
        state.status = status
        if status == .revoked { onRevoked() }
    }

    public func received(_ message: ComputerMessage) {
        switch message {
        case .sessions(let changed, let removed):
            sessionsChanged(changed, removed)
        case .entries(let session, let update):
            guard let key = state.sessions.first(where: { $0.session.id == session && !$0.isGone })?.key, openSessions.contains(key)
            else { return }
            if let next = applyUpdate(view(key).conversation, update) {
                conversationChanged(key, next, update.entries)
            } else if view(key).state == .current {
                requestOpen(key)
            }
        case .presentChanged(let present):
            state.isPresent = present
        case .accessChanged(let access):
            state.access = access
            saveSoon(computerFile)
        case .response, .bye, .unknown:
            break
        }
    }
}

private extension Reply {
    var isNotFound: Bool {
        if case .failure(let error) = self { error.code == .notFound } else { false }
    }
}

private func isSameRecord(_ one: Session, _ other: Session) -> Bool {
    one.record != nil && one.record == other.record
}

private func newKey(_ session: Session, epoch: String) -> String {
    session.record ?? "\(epoch)/\(session.id)"
}
