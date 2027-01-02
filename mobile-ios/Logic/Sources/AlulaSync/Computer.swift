import AlulaConnection
import AlulaProtocol
import Foundation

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
    /// How far the session is. Nil until the computer has said so, and never kept for later.
    public var progress: SessionProgress?
    /// The last question that was taken back. It is in the draft by then, but a text box on the screen has words of its own.
    public var returned: Returned?
}

/// With an `id`: the same words taken back twice are two.
public struct Returned: Equatable, Sendable {
    public var id: String
    public var question: String
}

public struct ComputerState: Equatable, Sendable {
    public var status = LinkStatus.connecting
    public var name = ""
    /// The address in use. Nil while there is no connection.
    public var address: String?
    public var access = Access.read
    /// Someone is using Alula on the computer, so this device need not call for attention.
    public var isPresent = false
    public var sessions: [LocalSession] = []
    /// By session key, like `drafts`.
    public var conversations: [String: ConversationView] = [:]
    public var drafts: [String: Draft] = [:]
    public var outbox: [OutgoingMessage] = []
    public var imageLimits: ImageLimits?
    public var canSeeArchive = false
    public var canSeeFiles = false
    public var canSeeProgress = false
    public var canFinish = false
    public var upload: Upload?
    /// Cards answered here that the computer has not taken away yet.
    public var answeredCards: Set<String> = []
}

/// What was put together but not sent.
public struct Draft: Equatable, Sendable {
    public var text = ""
    public var quotes: [String] = []
    public var images: [LocalImage] = []

    public init(text: String = "", quotes: [String] = [], images: [LocalImage] = []) {
        self.text = text
        self.quotes = quotes
        self.images = images
    }

    public var isEmpty: Bool { text.isEmpty && quotes.isEmpty && images.isEmpty }
}

/// The message whose pictures are on their way, and how far they are, from 0 to 1.
public struct Upload: Equatable, Sendable {
    public var message: String
    public var progress: Double
    public var image: Int = 1
    public var fraction: Double = 0
}

public enum ActionResult: Equatable, Sendable {
    case done
    /// Nothing was sent.
    case offline
    /// Sent, but nobody knows whether it was carried out.
    case lost
    case refused(ErrorCode)
    /// Not done, or not all of it: mostly something for the user to sort out.
    case stopped(Stop)
}

/// What was asked for, or why it is not there.
public enum Answer<Value: Sendable>: Sendable {
    case got(Value)
    case failed(ActionResult)
}

extension Answer: Equatable where Value: Equatable {}

private struct PendingAction {
    let id: String
    /// Nil for what does not belong to a session.
    let sessionKey: String?
    let operation: @Sendable (String) -> RemoteOperation
    let epoch: String
    let resendUntil: Int64
    let onEnd: @LogicActor (ActionResult, JSONValue?) -> Void
}

private struct WantedPicture: Hashable {
    let id: String
    let size: PictureSize
}

private struct Awaited {
    let id: String
    let session: String
    let timer: any Cancellable
    let onListed: @LogicActor (String?) -> Void
}

private let saveDelay: Int64 = 1500

/// Resending an old "stop" could stop a later answer, so an action is given up after this long.
private let actionResentWithin: Int64 = 30000

/// A new session may be listed a moment after the answer that names it.
private let listedWithin: Int64 = 5000

/// The computer keeps pictures for a while only. Sending them again must end some time.
private let maxImageLosses = 3

private let computerFile = "computer"
private let outboxFile = "outbox"
private let draftsFile = "drafts"
private let conversationFile = "conversation/"

/// Stands for the session key in the draft of a new chat. Only its pictures are kept there, and only while it is put together.
public let newChatKey = ""

/// Everything this app knows about one paired computer, kept in step with it.
@LogicActor
public final class Computer {
    private let store: any Store
    private let tools: any ConnectionTools
    /// The computer has removed this device. Everything about it must be deleted.
    private let onRevoked: @LogicActor () -> Void
    private let link: Link
    /// Text and files, apart from the conversations.
    public nonisolated let transfers: Transfers
    private var epoch = ""
    private var canReuse = false
    private var openSessions: [String] = []
    private final class OpenRequest: Sendable {}
    private var pendingOpens: [String: OpenRequest] = [:]
    private var actions: [PendingAction] = []
    private var actionTimers: [String: any Cancellable] = [:]
    private var saveTimers: [String: any Cancellable] = [:]
    private let images: ImageStore
    private let pictures: PictureCache
    private let pictureFetcher: PictureFetcher
    /// Who waits for a picture that is on its way.
    private var pictureWaiters: [WantedPicture: PictureLoad] = [:]
    /// How often the computer had lost the pictures of a message by the time it was sent.
    private var lostImages: [String: Int] = [:]
    private var awaited: [Awaited] = []
    /// Cards whose answer is still on its way.
    private var answering: Set<String> = []
    private var isDestroyed = false
    private var isShowing = false

    var onChange: @LogicActor () -> Void = {}
    /// The computer said where it can be reached. Gets what to make of the addresses known so far.
    var onAddresses: @LogicActor (_ change: ([KnownAddress]) -> [KnownAddress]) -> Void = { _ in }

    public nonisolated let observed = ObservedComputer()

    public private(set) var state = ComputerState() {
        didSet {
            show()
            onChange()
        }
    }

    public init(
        options: LinkOptions,
        name: String,
        store: any Store,
        files: any FileStore,
        tools: any ConnectionTools,
        onRevoked: @escaping @LogicActor () -> Void
    ) {
        self.store = store
        self.tools = tools
        self.onRevoked = onRevoked
        images = ImageStore(store)
        pictures = PictureCache(store)
        pictureFetcher = PictureFetcher(computerKey: options.computerKey, device: options.device, tools: tools)
        let link = Link(options: options, tools: tools)
        self.link = link
        transfers = Transfers(
            store: store,
            files: files,
            tools: tools,
            uploads: FileMover(computerKey: options.computerKey, device: options.device, tools: tools),
            downloads: FileMover(computerKey: options.computerKey, device: options.device, tools: tools)
        ) { [weak link] operation, onReply in
            if let link { link.request(operation, onReply: onReply) } else { onReply(.lost) }
        }
        transfers.onChange = { [weak self] in self?.onChange() }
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
            state.imageLimits = saved.imageLimits
            state.sessions = saved.sessions
        }
        state.outbox = decodeOutbox(store.readJson(outboxFile)).filter { $0.state != .delivered }
        state.drafts = decodeDrafts(store.readJson(draftsFile))
        state.drafts[newChatKey] = nil
        images.restore()
        pictures.restore()
        dropUnusedImages()
        transfers.restore()
    }

    /// `channel` is a connection that pairing already opened.
    public func start(_ channel: Channel? = nil) {
        link.start(channel)
    }

    public func stop() {
        link.stop()
        closePictures()
        transfers.stop()
        saveAll()
    }

    /// Stops for good and deletes the local copy.
    public func destroy() {
        isDestroyed = true
        link.stop()
        closePictures()
        transfers.destroy()
        saveTimers.values.forEach { $0.cancel() }
        saveTimers = [:]
        actions.forEach { finishAction($0.id, .lost) }
        awaited.forEach { stopWaiting($0.id, nil) }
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

    /// For the next time it connects.
    func setAddresses(_ addresses: [String]) {
        link.addresses = addresses
    }

    public func setForeground(_ isForeground: Bool, keepAlive: Bool = false) {
        // The system may end the app at any time from now on.
        if !isForeground {
            saveAll()
            transfers.saveNow()
        }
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
            let cached = store.readJson(conversationFile + key).flatMap { validatedCache(decodeConversation($0)) }
            changeView(key) { $0.conversation = cached }
        }
        requestOpen(key)
    }

    public func closeSession(_ key: String) {
        guard openSessions.contains(key) else { return }
        pendingOpens[key] = nil
        openSessions.removeAll { $0 == key }
        if isOnline, let session = session(key) { link.request(.sessionClose(session: session.id)) }
        if view(key).state != .missing {
            changeView(key) {
                $0.state = .cached
                $0.isLoadingEarlier = false
                $0.progress = nil
            }
        }
        changeView(key) { $0.conversation = $0.conversation.map { cacheTail($0) } }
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

    // MARK: Pictures

    /// A picture that `entry` lists. What is on this device needs no connection. `onResult` is called once.
    public func getPicture(
        _ key: String, entry: String, _ picture: Picture, _ size: PictureSize,
        progress: (@LogicActor (Int) -> Void)? = nil, onResult: @escaping @LogicActor (PictureResult) -> Void
    ) {
        if let data = localPicture(picture, size) { return onResult(.got(data)) }
        guard isOnline, let address = state.address else { return onResult(.offline) }
        // Those of another message can be asked for only once the computer has it.
        guard let session = session(key), let gen = view(key).conversation?.gen, view(key).state == .current else { return onResult(.failed) }
        let wanted = WantedPicture(id: picture.id, size: size)
        if let load = pictureWaiters[wanted] { return load.join(progress, onResult) }
        let load = PictureLoad()
        load.join(progress, onResult)
        pictureWaiters[wanted] = load
        let ask = PictureRequest(session: session.id, gen: gen, entry: entry, image: picture.id, size: size)
        pictureFetcher.fetch(address, ask, progress: { load.report($0) }) { [weak self] end in
            guard let self else { return }
            let result: PictureResult
            switch end {
            case .fetched(let data) where size == .full && (Int64(data.count) != picture.bytes || pictureId(data) != picture.id):
                result = .failed
            case .fetched(let data):
                if !isDestroyed { pictures.add(picture.id, size, data) }
                result = .got(data)
            case .missing(let why): result = .missing(why)
            case .refused, .interrupted: result = .failed
            }
            pictureWaiters.removeValue(forKey: wanted)?.finish(result)
        }
    }

    /// A picture that is on this device already, or nil.
    public func keptPicture(_ picture: Picture, _ size: PictureSize) -> [UInt8]? { localPicture(picture, size) }

    /// How many bytes the pictures take that are kept here.
    public var pictureBytes: Int { pictures.used }

    /// Shown again, they are fetched again.
    public func clearPictures() { pictures.clear() }

    /// The whole one will do for a small one. One that was sent from here is here from the start.
    private func localPicture(_ picture: Picture, _ size: PictureSize) -> [UInt8]? {
        if let data = pictures.read(picture.id, size) { return data }
        if size == .thumb, let data = pictures.read(picture.id, .full) { return data }
        let unsent = state.outbox.lazy.flatMap(\.images).first { $0.picture.id == picture.id }
        return unsent.flatMap { images.read($0.id) }
    }

    /// What was sent stays to be looked at, and need not come back from the computer.
    private func keepPictures(_ sent: [LocalImage]) {
        for image in sent {
            if let data = images.read(image.id) { pictures.add(image.picture.id, .full, data) }
        }
    }

    private func closePictures() {
        pictureFetcher.close()
        let waiting = Array(pictureWaiters.values)
        pictureWaiters = [:]
        waiting.forEach { $0.finish(.offline) }
    }

    // MARK: Messages

    public func setDraft(_ key: String, _ text: String) {
        changeDraft(key) { $0.text = text }
    }

    public func addQuote(_ key: String, _ text: String) {
        if !isBlank(text) { changeDraft(key) { $0.quotes.append(trimmed(text)) } }
    }

    public func removeQuote(_ key: String, _ index: Int) {
        changeDraft(key) { if $0.quotes.indices.contains(index) { $0.quotes.remove(at: index) } }
    }

    /// Adds pictures to the draft, as many as one message may have. False when one could not be kept.
    public func addImages(_ key: String, _ prepared: [PreparedImage]) -> Bool {
        if isDestroyed { return false }
        let limit = Int(state.imageLimits?.count ?? 0)
        var isKept = true
        for one in prepared {
            if (state.drafts[key]?.images.count ?? 0) >= limit { break }
            if let image = storeImage(one) { changeDraft(key) { $0.images.append(image) } } else { isKept = false }
        }
        // Unlike the text, nobody else remembers these.
        saveNow(draftsFile)
        dropUnusedImages()
        return isKept
    }

    private func storeImage(_ one: PreparedImage) -> LocalImage? {
        let picture = Picture(id: pictureId(one.data), width: one.width, height: one.height, bytes: Int64(one.data.count))
        let thumbnail = Data(one.thumbnail).base64EncodedString()
        let image = LocalImage(id: tools.createId(), size: one.data.count, thumbnail: thumbnail, picture: picture)
        return images.add(image.id, one.data) ? image : nil
    }

    /// The target draft belongs to its composer. Forwarding goes straight to the outbox.
    public func forwardMessage(_ key: String, _ text: String, images prepared: [PreparedImage]) -> Bool {
        guard !isDestroyed, !isBlank(text), state.access != .read,
              state.sessions.contains(where: { $0.key == key && !$0.isGone }),
              prepared.count <= (state.imageLimits?.count ?? 0),
              prepared.allSatisfy({ $0.data.count <= (state.imageLimits?.bytes ?? 0) }) else { return false }
        var saved: [LocalImage] = []
        for one in prepared {
            guard let image = storeImage(one) else {
                dropUnusedImages()
                return false
            }
            saved.append(image)
        }
        return sendMessage(key, text, images: saved)
    }

    public func removeImage(_ key: String, _ id: String) {
        changeDraft(key) { draft in draft.images.removeAll { $0.id == id } }
        saveNow(draftsFile)
        dropUnusedImages()
    }

    /// With its quotes and pictures.
    public func deleteDraft(_ key: String) {
        changeDraft(key) { $0 = Draft() }
        saveNow(draftsFile)
        dropUnusedImages()
    }

    /// Sends the draft with `text` as it is now. Every message needs words: `forImages` stands in when there are only pictures.
    public func sendDraft(_ key: String, _ text: String, _ delivery: Delivery, forImages: String) {
        let draft = state.drafts[key] ?? Draft()
        let whole = composeMessage(draft.quotes, text)
        if whole.isEmpty && draft.images.isEmpty { return }
        // The message is saved before the draft is gone.
        guard sendMessage(key, whole.isEmpty ? forImages : whole, delivery, images: draft.images) else { return }
        changeDraft(key) { $0 = Draft() }
        saveNow(draftsFile)
    }

    private func changeDraft(_ key: String, _ change: (inout Draft) -> Void) {
        if isDestroyed { return }
        var draft = state.drafts[key] ?? Draft()
        change(&draft)
        state.drafts[key] = draft.isEmpty ? nil : draft
        saveSoon(draftsFile)
        if draft.isEmpty { dropEmptyGone() }
    }

    @discardableResult
    public func sendMessage(_ key: String, _ text: String, _ delivery: Delivery = .queue, images: [LocalImage] = []) -> Bool {
        if isDestroyed { return false }
        let id = tools.createId()
        state.outbox.append(
            OutgoingMessage(id: id, sessionKey: key, text: text, delivery: delivery, createdAt: tools.now(), images: images)
        )
        guard persistOutbox() else {
            fail(id, .storage)
            return false
        }
        flushOutbox()
        return true
    }

    // Cache writes are best effort. A message may only leave after the exact snapshot is durable.
    private func persistOutbox() -> Bool {
        let bytes = AlulaProtocol.writeJson(encodeOutbox(state.outbox))
        store.write(outboxFile, bytes)
        return store.read(outboxFile) == bytes
    }

    /// Trying again is a new message with a new id: the old one was answered, or may have arrived.
    public func retryMessage(_ id: String) {
        guard let message = state.outbox.first(where: { $0.id == id }), message.state == .failed || message.state == .unsure else { return }
        let previous = state.outbox
        state.outbox.removeAll { $0.id == id }
        state.outbox.append(OutgoingMessage(id: tools.createId(), sessionKey: message.sessionKey, text: message.text,
                                            delivery: message.delivery, createdAt: tools.now(), images: message.images))
        guard persistOutbox() else {
            state.outbox = previous
            return
        }
        flushOutbox()
    }

    public func discardMessage(_ id: String) {
        state.outbox.removeAll { $0.id == id }
        saveNow(outboxFile)
        dropUnusedImages()
        dropEmptyGone()
    }

    // MARK: Actions. Not kept while offline: a stop or an approval is meant for now, not for later.

    public func stopTurn(_ key: String, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }) {
        // Nothing runs any more in a session that is gone.
        act(key, { onResult($0 == .refused(.notFound) ? .done : $0) }) { .turnStop(session: $0) }
    }

    /// Stops one background task, and nothing else. The computer says later how it ended.
    public func stopTask(_ key: String, _ task: String, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }) {
        // It ended by itself first.
        act(key, { onResult($0 == .refused(.alreadyHandled) ? .done : $0) }) { .taskStop(session: $0, task: task) }
    }

    public func sendNextQueued(_ key: String, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }) {
        act(key, onResult) { .queueNext(session: $0) }
    }

    public func markSeen(_ key: String) {
        act(key, { _ in }) { .sessionSeen(session: $0) }
    }

    public func setMuted(_ key: String, _ isMuted: Bool, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }) {
        act(key, onResult) { .sessionMute(session: $0, muted: isMuted) }
    }

    public func setMode(_ key: String, _ mode: String, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }) {
        act(key, onResult) { .modeSet(session: $0, mode: mode) }
    }

    /// What is nil stays as it is.
    public func setModel(
        _ key: String, model: String? = nil, effort: String? = nil, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }
    ) {
        act(key, onResult) { .modelSet(session: $0, model: model, effort: effort) }
    }

    /// Once for each card, however often it is called: until the computer says no, the first answer counts.
    public func answerCard(
        _ key: String, _ card: String, _ answer: CardAnswer, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }
    ) {
        if state.answeredCards.contains(card) { return }
        let isSetup = session(key)?.cards.contains { $0.id == card && $0.content.isSetup } == true
        answering.insert(card)
        state.answeredCards.insert(card)
        act(key, { [weak self] result in
            guard let self else { return }
            answering.remove(card)
            // Someone answered it on the computer first. That is as good as done.
            let isSettled = result == .done || result == .refused(.alreadyHandled)
            // Refusing a setup command takes the session away, whoever did it.
            let isDone = isSettled || isSetup && result == .refused(.notFound)
            // Some agents keep a plan open when it is refused without a comment, so it stays answerable.
            let mayStay = answer.isPlainRefusal && session(key)?.cards.contains { $0.id == card && $0.content.isPlan } == true
            if !isDone || mayStay { state.answeredCards.remove(card) }
            onResult(isDone ? .done : result)
        }) { .answerCard(session: $0, card: card, answer: answer) }
    }

    /// `chat` comes from `NewChat.start`, and takes the pictures of `newChatKey` along.
    /// The result is the key of the new session, listed and ready to be opened.
    public func startSession(_ chat: RemoteOperation, onResult: @escaping @LogicActor (Answer<String>) -> Void) {
        let pictures = state.drafts[newChatKey]?.images ?? []
        start(chat.with(images: pictures.map(\.id)), pictures, losses: 0, onResult)
    }

    private func start(
        _ chat: RemoteOperation, _ pictures: [LocalImage], losses: Int, _ onResult: @escaping @LogicActor (Answer<String>) -> Void
    ) {
        guard isOnline else { return onResult(.failed(.offline)) }
        uploadForStart(pictures[...]) { [weak self] failure in
            if let failure { return onResult(.failed(failure)) }
            guard let self else { return }
            if case .sessionStart(let project, _, _, _, _, _, _, _, _, let source?) = chat {
                guard canReuse, state.sessions.contains(where: {
                    !$0.isGone && $0.session.id == source && $0.session.project?.path == project && $0.session.branch != nil
                }) else { return onResult(.failed(.refused(.notPossible))) }
            }
            perform(nil, { _ in chat }) { [weak self] result, data in
                guard let self else { return }
                if result == .refused(.imageMissing) && losses < maxImageLosses {
                    return start(chat, pictures, losses: losses + 1, onResult)
                }
                if result == .done && decodeStop(data) == nil && !pictures.isEmpty {
                    keepPictures(pictures)
                    deleteDraft(newChatKey)
                }
                started(result, data, onResult)
            }
        }
    }

    /// `onEnd` gets why they did not all arrive, or nil. Nothing was started then, so the user may simply try again.
    private func uploadForStart(_ pictures: ArraySlice<LocalImage>, _ onEnd: @escaping @LogicActor (ActionResult?) -> Void) {
        guard let image = pictures.first else { return onEnd(nil) }
        guard let data = images.read(image.id) else { return onEnd(.refused(.imageMissing)) }
        ImageUpload(
            id: image.id,
            data: data,
            request: { [link] in link.request($0, onReply: $1) },
            isCancelled: { [weak self] in self?.state.drafts[newChatKey]?.images.contains { $0.id == image.id } != true },
            onProgress: { _ in },
            onEnd: { [weak self] end in
                switch end {
                case .done: self?.uploadForStart(pictures.dropFirst(), onEnd)
                case .cancelled, .interrupted: onEnd(.offline)
                case .refused(let code): onEnd(.refused(code))
                }
            }
        ).start()
    }

    /// Goes on with another agent, in a new session that has the history.
    public func carrySession(_ key: String, _ agent: String, onResult: @escaping @LogicActor (Answer<String>) -> Void) {
        perform(key, { .sessionCarry(session: $0, agent: agent) }) { [weak self] result, data in self?.started(result, data, onResult) }
    }

    /// Leaves this session as it is, and opens a new one with everything up to `entry`, the last answer of a turn.
    public func forkSession(_ key: String, _ entry: String, onResult: @escaping @LogicActor (Answer<String>) -> Void) {
        guard let gen = view(key).conversation?.gen else { return onResult(.failed(.refused(.notFound))) }
        perform(key, { .sessionFork(session: $0, gen: gen, entry: entry) }) { [weak self] result, data in self?.started(result, data, onResult) }
    }

    /// Like `forkSession` after its last answer, but the session need not be open.
    public func forkWhole(_ key: String, onResult: @escaping @LogicActor (Answer<String>) -> Void) {
        perform(key, { .sessionFork(session: $0) }) { [weak self] result, data in self?.started(result, data, onResult) }
    }

    // MARK: Managing sessions. What is archived has no key: its record names it.

    public func setPinned(_ key: String, _ isPinned: Bool, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }) {
        act(key, onResult) { .sessionPin(session: $0, pinned: isPinned) }
    }

    public func setUnread(_ key: String, _ isUnread: Bool, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }) {
        act(key, onResult) { .sessionUnread(session: $0, unread: isUnread) }
    }

    /// An empty name brings back the title it had by itself.
    public func renameSession(_ key: String, _ name: String, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }) {
        act(key, onResult) { .sessionRename(session: $0, name: name) }
    }

    /// What was not sent stays, for when it is brought back. Unless `isWarned`, it is refused with
    /// `ErrorCode.backgroundRunning` when that would stop background tasks.
    public func archiveSession(_ key: String, isWarned: Bool, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }) {
        act(key, { [weak self] result in
            let end = doneWhenGone(result)
            if end == .done { self?.leave(key) }
            onResult(end)
        }) { .sessionArchive(session: $0, warned: isWarned) }
    }

    /// Also drops what was not sent. `forever`: the agent's own copy goes as well. `isWarned`: as in `archiveSession`.
    public func deleteSession(
        _ key: String, forever: Bool, isWarned: Bool, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }
    ) {
        act(key, { [weak self] result in
            let end = doneWhenGone(result)
            if end == .done {
                self?.dropUnsent(key)
                self?.leave(key)
            }
            onResult(end)
        }) { .sessionDelete(session: $0, forever: forever, warned: isWarned) }
    }

    public func previewArchived(_ record: String, onResult: @escaping @LogicActor (Answer<ArchivePreview>) -> Void) {
        ask(.archivePreview(record: record), onResult, decodeArchivePreview)
    }

    public func getArchive(onResult: @escaping @LogicActor (Answer<Archive>) -> Void) {
        ask(.archiveList, onResult, decodeArchive)
    }

    /// The result is the key of the session, listed again.
    public func restoreArchived(_ record: String, onResult: @escaping @LogicActor (Answer<String>) -> Void) {
        perform(nil, { _ in .archiveRestore(record: record) }) { [weak self] result, data in self?.started(result, data, onResult) }
    }

    public func deleteArchived(_ record: String, forever: Bool, onResult: @escaping @LogicActor (ActionResult) -> Void = { _ in }) {
        perform(nil, { _ in .archiveDelete(record: record, forever: forever) }) { [weak self] result, _ in
            let end = doneWhenGone(result)
            if let self, end == .done {
                for local in state.sessions where local.isGone && local.session.record == record { dropUnsent(local.key) }
                dropEmptyGone()
            }
            onResult(end)
        }
    }

    private func dropUnsent(_ key: String) {
        state.drafts[key] = nil
        state.outbox.removeAll { $0.sessionKey == key }
        saveNow(draftsFile)
        saveNow(outboxFile)
        dropUnusedImages()
    }

    /// The user is done with it, so it does not stay open to say that it is gone. The computer may take it off the list later.
    private func leave(_ key: String) {
        openSessions.removeAll { $0 == key }
        if session(key) == nil {
            state.conversations[key] = nil
        } else {
            changeView(key) {
                $0.state = .cached
                $0.progress = nil
            }
        }
        dropEmptyGone()
    }

    private func started(_ result: ActionResult, _ data: JSONValue?, _ onResult: @escaping @LogicActor (Answer<String>) -> Void) {
        if result != .done { return onResult(.failed(result)) }
        if let stop = decodeStop(data) { return onResult(.failed(.stopped(stop))) }
        let id = tools.createId()
        let timer = tools.after(listedWithin) { [weak self] in self?.stopWaiting(id, nil) }
        awaited.append(Awaited(id: id, session: decodeStarted(data), timer: timer) { key in
            onResult(key.map { .got($0) } ?? .failed(.lost))
        })
        checkAwaited()
    }

    private func checkAwaited() {
        for one in awaited {
            if let local = state.sessions.first(where: { $0.session.id == one.session && !$0.isGone }) { stopWaiting(one.id, local.key) }
        }
    }

    private func stopWaiting(_ id: String, _ key: String?) {
        guard let index = awaited.firstIndex(where: { $0.id == id }) else { return }
        let one = awaited.remove(at: index)
        one.timer.cancel()
        one.onListed(key)
    }

    // MARK: Finishing. What was looked at has a mark, and only that is acted on.

    /// Whether a pull request can be opened for the branch of the session, and what it would be.
    public func preparePull(_ key: String, onResult: @escaping @LogicActor (Answer<PullReady>) -> Void) {
        askAbout(key, { .pullReady(session: $0) }, onResult, decodePullReady)
    }

    /// Lets an agent write the title and the description. Takes a while.
    public func writePull(_ key: String, mark: String, onResult: @escaping @LogicActor (Answer<PullWords>) -> Void) {
        askAbout(key, { .pullWrite(session: $0, mark: mark) }, onResult, decodePullWords)
    }

    /// Pushes the branch and opens the pull request. `lost`: nobody knows, so look again before trying again.
    public func createPull(_ key: String, _ order: PullOrder, onResult: @escaping @LogicActor (Answer<PullRequest>) -> Void) {
        perform(key, {
            .pullCreate(session: $0, mark: order.mark, title: order.title, body: order.body, base: order.base, draft: order.isDraft)
        }) { result, data in
            onResult(answer(of: result, data, decodeCreated))
        }
    }

    /// The checks and opinions of a pull request of this session, by its address.
    public func getPullDetail(_ key: String, url: String, onResult: @escaping @LogicActor (Answer<PullDetail>) -> Void) {
        askAbout(key, { .pullChecks(session: $0, url: url) }, onResult, decodePullDetail)
    }

    /// What the agent would get. Show it before `sendHandOver`.
    public func prepareHandOver(
        _ key: String, mark: String, _ what: HandOverKind, onResult: @escaping @LogicActor (Answer<HandOver>) -> Void
    ) {
        askAbout(key, { .pullHand(session: $0, mark: mark, what: what) }, onResult, decodeHandOver)
    }

    public func sendHandOver(_ key: String, _ hand: String, onResult: @escaping @LogicActor (ActionResult) -> Void) {
        act(key, onResult) { .pullSend(session: $0, hand: hand) }
    }

    /// Goes back to before the question `entry`, which returns to the draft, in front of what is there. Files stay as they are.
    public func revertSession(_ key: String, _ entry: String, onResult: @escaping @LogicActor (ActionResult) -> Void) {
        guard let gen = view(key).conversation?.gen else { return onResult(.refused(.notFound)) }
        perform(key, { .sessionRevert(session: $0, gen: gen, entry: entry) }) { [weak self] result, data in
            let question = decodeReverted(data)
            if let self, result == .done, !question.isEmpty {
                changeDraft(key) { $0.text = joinDraft(question, $0.text) }
                saveNow(draftsFile)
                if openSessions.contains(key) {
                    let returned = Returned(id: tools.createId(), question: question)
                    changeView(key) { $0.returned = returned }
                }
            }
            onResult(result)
        }
    }

    /// What would be lost with the worktree of the session.
    public func checkTree(_ key: String, onResult: @escaping @LogicActor (Answer<TreeCheck>) -> Void) {
        askAbout(key, { .treeCheck(session: $0) }, onResult, decodeTreeCheck)
    }

    /// Also drops what was not sent. The sessions in it leave the list.
    public func removeTree(
        _ key: String, mark: String, deletesBranch: Bool, onResult: @escaping @LogicActor (ActionResult) -> Void
    ) {
        perform(key, { .treeRemove(session: $0, mark: mark, deletesBranch: deletesBranch) }) { [weak self] result, data in
            let stop = result == .done ? decodeStop(data) : nil
            let end = stop.map(ActionResult.stopped) ?? doneWhenGone(result)
            if end == .done || stop?.why.isRemoved == true {
                self?.dropUnsent(key)
                self?.leave(key)
            }
            onResult(end)
        }
    }

    // MARK: Questions. Asking again does no harm, so they are not repeated on the next connection.

    public func getModelOptions(_ key: String, onResult: @escaping @LogicActor (Answer<ModelOptions>) -> Void) {
        askAbout(key, { .sessionOptions(session: $0) }, onResult, decodeModelOptions)
    }

    public func getChanges(_ key: String, onResult: @escaping @LogicActor (Answer<Changes>) -> Void) {
        askAbout(key, { .changesList(session: $0) }, onResult, decodeChanges)
    }

    /// What was changed in a file, with its `path` as `getChanges` lists it.
    public func getDiff(_ key: String, _ path: String, onResult: @escaping @LogicActor (Answer<FileContent>) -> Void) {
        askAbout(key, { .changesDiff(session: $0, path: path) }, onResult, decodeDiff)
    }

    /// A file in the folder of the session.
    public func readFile(_ key: String, _ path: String, onResult: @escaping @LogicActor (Answer<FileContent>) -> Void) {
        askAbout(key, { .fileRead(session: $0, path: path) }, onResult, decodeFile)
    }

    /// The last part of what a background task wrote. `known` comes back when nothing was added to it.
    public func getTaskOutput(
        _ key: String,
        _ task: String,
        known: TaskOutput?,
        onResult: @escaping @LogicActor (Answer<TaskOutput>) -> Void
    ) {
        askAbout(key, { .taskOutputGet(session: $0, task: task, mark: known?.mark) }, onResult) { decodeTaskOutput($0, known: known) }
    }

    public func getPulls(_ key: String, onResult: @escaping @LogicActor (Answer<PullRequests>) -> Void) {
        askAbout(key, { .pullList(session: $0) }, onResult, decodePulls)
    }

    public func getStartOptions(onResult: @escaping @LogicActor (Answer<StartOptions>) -> Void) {
        ask(.startOptions, { [weak self] answer in
            if case .got(let options) = answer { self?.canReuse = options.canReuse }
            onResult(answer)
        }, decodeStartOptions)
    }

    public func desktopUpdate(action: String, target: String, onResult: @escaping @LogicActor (Answer<DesktopUpdate>) -> Void) {
        ask(.desktopUpdate(action: action, target: target), onResult, decodeDesktopUpdate)
    }

    public func schedules(action: String, id: String?, plan: SchedulePlan?, onResult: @escaping @LogicActor (Answer<Schedules>) -> Void) {
        ask(.schedule(action: action, id: id, plan: plan), onResult, decodeSchedules)
    }

    /// What is left of each account on the computer.
    public func getQuotas(onResult: @escaping @LogicActor (Answer<[Quota]>) -> Void) {
        ask(.quotaGet, onResult, decodeQuotas)
    }

    /// Without a path, the top: the home folder and the drives.
    public func getFolders(_ path: String?, onResult: @escaping @LogicActor (Answer<Folders>) -> Void) {
        ask(.folderList(path: path), onResult, decodeFolders)
    }

    /// Asks GitHub, which can take a while. Empty words to `search` for bring the latest.
    public func getIssues(_ project: String, _ repo: String?, search: String, onResult: @escaping @LogicActor (Answer<IssueList>) -> Void) {
        let words = search.trimmingCharacters(in: .whitespacesAndNewlines)
        ask(.issueList(project: project, repo: repo, search: words.isEmpty ? nil : words), onResult, decodeIssues, stopIn: decodeIssuesStop)
    }

    /// `issue` is a number, `#7` or a link.
    public func getIssue(_ project: String, _ repo: String?, _ issue: String, onResult: @escaping @LogicActor (Answer<IssueView>) -> Void) {
        ask(.issueGet(project: project, repo: repo, issue: issue.trimmingCharacters(in: .whitespacesAndNewlines)), onResult, decodeIssue)
    }

    private func askAbout<Value>(
        _ key: String,
        _ operation: (String) -> RemoteOperation,
        _ onResult: @escaping @LogicActor (Answer<Value>) -> Void,
        _ decode: @escaping @Sendable (JSONValue?) -> Value
    ) {
        guard isOnline else { return onResult(.failed(.offline)) }
        guard let session = session(key) else { return onResult(.failed(.refused(.notFound))) }
        ask(operation(session.id), onResult, decode)
    }

    private func ask<Value>(
        _ operation: RemoteOperation,
        _ onResult: @escaping @LogicActor (Answer<Value>) -> Void,
        _ decode: @escaping @Sendable (JSONValue?) -> Value,
        stopIn: @escaping @Sendable (JSONValue?) -> Stop? = decodeStop
    ) {
        guard isOnline else { return onResult(.failed(.offline)) }
        link.request(operation) { reply in
            switch reply {
            case .success(let data): onResult(answer(of: .done, data, decode, stopIn: stopIn))
            case .failure(let error): onResult(.failed(.refused(error.code)))
            case .tooLong: onResult(.failed(.refused(.badRequest)))
            case .lost: onResult(.failed(.lost))
            }
        }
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

    private func greeted(_ hello: Hello, at address: String) {
        confirm(Set(state.outbox.filter { $0.epoch != nil && hello.accepted.contains($0.id) }.map(\.id)))
        let isSameRun = hello.epoch == epoch
        let previous = state.sessions
        let sessions = hello.sessions.map { session in
            let known = previous.first {
                (isSameRun && !$0.isGone && $0.session.id == session.id) || isSameRecord($0.session, session)
            }
            return LocalSession(key: known?.key ?? newKey(session, epoch: hello.epoch), session: session)
        }
        // The tasks in it are known by numbers that begin again with every run, and with every id.
        let sameProgress = Set(sessions.filter { now in
            isSameRun && hello.canSeeProgress && previous.contains { $0.key == now.key && $0.session.id == now.session.id }
        }.map(\.key))
        epoch = hello.epoch
        canReuse = false
        let kept = Set(sessions.map(\.key))
        let left = previous.filter { !kept.contains($0.key) }
        // Online first: opening and sending below depend on it.
        var next = state
        next.status = .online
        next.address = address
        if !hello.computer.name.isEmpty { next.name = hello.computer.name }
        next.access = hello.access
        next.isPresent = hello.present
        next.imageLimits = hello.images
        next.canSeeArchive = hello.canSeeArchive
        next.canSeeFiles = hello.canSeeFiles
        next.canSeeProgress = hello.canSeeProgress
        next.canFinish = hello.canFinish
        // An answer still on its way is sent again below. Until then the card must not be answered twice.
        next.answeredCards = answering
        next.sessions = sessions + withUnsent(left)
        for key in next.conversations.keys {
            next.conversations[key]?.state = .cached
            next.conversations[key]?.isLoadingEarlier = false
            if !sameProgress.contains(key) { next.conversations[key]?.progress = nil }
        }
        next.outbox = afterReconnect(state.outbox, epoch: hello.epoch, now: tools.now(), rejected: hello.rejected)
        state = next
        forget(left)
        confirmQueued(sessions)
        saveNow(computerFile)
        saveNow(outboxFile)
        openSessions.forEach { requestOpen($0) }
        resendActions()
        checkAwaited()
        flushOutbox()
    }

    private func sessionsChanged(_ changed: [Session], _ removed: [String]) {
        var incoming = changed
        func take(_ matches: (Session) -> Bool) -> Session? {
            incoming.firstIndex(where: matches).map { incoming.remove(at: $0) }
        }
        var sessions: [LocalSession] = []
        var left: [LocalSession] = []
        var reopened: [String] = []
        for known in state.sessions {
            if !known.isGone && !removed.contains(known.session.id) {
                let next = take { $0.id == known.session.id }
                sessions.append(LocalSession(key: known.key, session: next ?? known.session))
            } else if let same = take({ isSameRecord(known.session, $0) }) {
                // Opened on the computer, a session out of its history comes back under another id.
                reopened.append(known.key)
                sessions.append(LocalSession(key: known.key, session: same))
            } else {
                left.append(known)
            }
        }
        for session in incoming {
            let key = newKey(session, epoch: epoch)
            // Back after all, for example because deleting it failed.
            if openSessions.contains(key) { reopened.append(key) }
            sessions.append(LocalSession(key: key, session: session))
        }
        state.sessions = sessions + withUnsent(left)
        state.answeredCards.formIntersection(answering.union(sessions.flatMap { $0.session.cards.map(\.id) }))
        checkAwaited()
        confirmQueued(sessions)
        forget(left)
        for key in reopened where openSessions.contains(key) {
            changeView(key) { $0.progress = nil }
            requestOpen(key)
        }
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
        // One that never started leaves nothing to look at, so it does not even stay open.
        for local in left where local.session.record == nil && keys.contains(local.key) && view(local.key).conversation?.entries.isEmpty != false {
            openSessions.removeAll { $0 == local.key }
        }
        for key in keys {
            saveTimers.removeValue(forKey: conversationFile + key)?.cancel()
            store.remove(conversationFile + key)
            if openSessions.contains(key) {
                changeView(key) {
                    $0.state = .missing
                    $0.progress = nil
                }
            } else {
                state.conversations[key] = nil
            }
        }
        // What is left in the outbox was delivered.
        state.outbox.removeAll { keys.contains($0.sessionKey) && !openSessions.contains($0.sessionKey) }
        saveSoon(outboxFile)
    }

    private func requestOpen(_ key: String, full: Bool = false) {
        guard isOnline, let session = session(key), openSessions.contains(key) else { return }
        let baseline = view(key).conversation.map { KnownEntries(gen: $0.gen, rev: $0.rev) }
        let known = baseline.flatMap { !full && !$0.gen.allSatisfy(\.isWhitespace) && $0.rev >= 0 ? $0 : nil }
        let request = OpenRequest()
        pendingOpens[key] = request
        // Those the computer already had when it was asked are covered by its answer.
        let covered = Set(state.outbox.filter { $0.sessionKey == key && $0.state == .delivered }.map(\.id))
        changeView(key) { $0.state = .opening }
        link.request(.sessionOpen(session: session.id, known: known, progress: state.canSeeProgress)) { [weak self] reply in
            guard let self, pendingOpens[key] === request else { return }
            pendingOpens[key] = nil
            guard openSessions.contains(key), self.session(key)?.id == session.id else { return }
            switch reply {
            case .success(let data):
                let current = view(key).conversation
                let update = decodeEntries(data)
                if current?.gen != baseline?.gen { return requestOpen(key) }
                if let current, current.rev != baseline?.rev, current.gen == update.gen, current.rev > update.rev {
                    return requestOpen(key)
                }
                opened(key, update, covered: covered, full: known == nil)
            case .failure:
                changeView(key) { $0.state = reply.isNotFound ? .missing : .cached }
            case .lost, .tooLong:
                break
            }
        }
    }

    private func opened(_ key: String, _ update: EntriesUpdate, covered: Set<String>, full: Bool) {
        if let opened = applyOpened(full ? nil : view(key).conversation, update) {
            changeView(key) { $0.state = .current }
            confirm(covered)
            conversationChanged(key, opened, update.entries)
            return
        }
        // Retry once without a cursor, keeping the readable copy until a valid reset arrives.
        changeView(key) { $0.state = .cached }
        if !full { requestOpen(key, full: true) }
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
        let arrived = state.outbox.filter { ids.contains($0.id) }
        if arrived.isEmpty { return }
        state.outbox.removeAll { ids.contains($0.id) }
        for message in arrived where message.state != .delivered { keepPictures(message.images) }
        saveNow(outboxFile)
        dropUnusedImages()
    }

    private func dropUnusedImages() {
        let unsent = state.outbox.filter { $0.state != .delivered }.flatMap(\.images)
        images.keepOnly(Set((state.drafts.values.flatMap(\.images) + unsent).map(\.id)))
    }

    private func flushOutbox() {
        while isOnline, let message = nextToSend(state.outbox, uploading: state.upload?.message, epoch: epoch) {
            guard let session = session(message.sessionKey) else {
                fail(message.id, .sessionGone)
                continue
            }
            if needsUpload(message, epoch: epoch) {
                state.upload = Upload(message: message.id, progress: 0)
                upload(message, from: 0, to: epoch)
                continue
            }
            // Saved as sent before it is sent: if the app dies in between, it must not go out twice.
            guard let index = state.outbox.firstIndex(where: { $0.id == message.id }) else { return }
            state.outbox[index].state = .sent
            state.outbox[index].epoch = epoch
            guard persistOutbox() else {
                if message.epoch == nil { fail(message.id, .storage) }
                else { changeMessage(message.id) { $0.state = .unsure } }
                continue
            }
            deliver(message, session.id)
        }
    }

    /// The message stays `waiting` meanwhile: a lost connection or a closed app only means starting over.
    private func upload(_ message: OutgoingMessage, from index: Int, to uploadedTo: String) {
        guard index < message.images.count else {
            // Now it needs no upload any more, and is next in line.
            changeMessage(message.id) { $0.uploadedTo = uploadedTo }
            return uploadEnded()
        }
        let image = message.images[index]
        guard let data = images.read(image.id) else {
            fail(message.id, .imageLost)
            return uploadEnded()
        }
        let before = message.images[..<index].reduce(0) { $0 + $1.size }
        let total = Double(message.images.reduce(0) { $0 + $1.size })
        if index > 0 { state.upload = Upload(message: message.id, progress: Double(before) / total, image: index + 1) }
        ImageUpload(
            id: image.id,
            data: data,
            request: { [link] in link.request($0, onReply: $1) },
            isCancelled: { [weak self] in self?.state.outbox.contains { $0.id == message.id } != true },
            onProgress: { [weak self] in self?.state.upload = Upload(message: message.id, progress: Double(before + $0) / total, image: index + 1, fraction: Double($0) / Double(image.size)) },
            onEnd: { [weak self] end in
                guard let self else { return }
                switch end {
                case .done: upload(message, from: index + 1, to: uploadedTo)
                case .cancelled: uploadEnded()
                // The next greeting starts it again.
                case .interrupted: state.upload = nil
                case .refused(let code):
                    fail(message.id, code == .badRequest ? .imageRefused : .refused(code))
                    uploadEnded()
                }
            }
        ).start()
    }

    private func uploadEnded() {
        state.upload = nil
        flushOutbox()
    }

    private func deliver(_ message: OutgoingMessage, _ session: String) {
        let operation = RemoteOperation.messageSend(
            session: session, text: message.text, delivery: message.delivery, images: message.images.map(\.id)
        )
        link.request(operation, id: message.id) { [weak self] reply in
            switch reply {
            case .success:
                self?.changeMessage(message.id) { $0.state = .delivered }
                self?.keepPictures(message.images)
                self?.dropUnusedImages()
            case .failure(let error): self?.refused(message.id, error.code)
            case .tooLong: self?.fail(message.id, .tooLong)
            // It stays as sent, and the next greeting decides what to do with it.
            case .lost: break
            }
        }
    }

    private func refused(_ id: String, _ code: ErrorCode) {
        let losses = lostImages[id] ?? 0
        if code != .imageMissing || losses >= maxImageLosses { return fail(id, .refused(code)) }
        lostImages[id] = losses + 1
        // Not carried out, so the same id may be used again once the pictures are back.
        changeMessage(id) {
            $0.state = .waiting
            $0.epoch = nil
            $0.uploadedTo = nil
        }
        flushOutbox()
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
        perform(key, operation) { result, _ in onResult(result) }
    }

    /// `operation` gets the id of the session, or nothing when `key` is nil.
    private func perform(
        _ key: String?,
        _ operation: @escaping @Sendable (String) -> RemoteOperation,
        _ onEnd: @escaping @LogicActor (ActionResult, JSONValue?) -> Void
    ) {
        guard isOnline else { return onEnd(.offline, nil) }
        let action = PendingAction(
            id: tools.createId(), sessionKey: key, operation: operation, epoch: epoch,
            resendUntil: tools.uptime() + actionResentWithin, onEnd: onEnd
        )
        actions.append(action)
        sendAction(action)
    }

    private func sendAction(_ action: PendingAction) {
        // Only the wait for reconnection is bounded. An in-flight request can take longer.
        actionTimers.removeValue(forKey: action.id)?.cancel()
        let session = action.sessionKey.flatMap { self.session($0) }
        if action.sessionKey != nil && session == nil { return finishAction(action.id, .refused(.notFound)) }
        link.request(action.operation(session?.id ?? ""), id: action.id) { [weak self] reply in
            guard let self else { return }
            switch reply {
            case .success(let data): finishAction(action.id, .done, data)
            case .failure(let error): finishAction(action.id, .refused(error.code))
            case .tooLong: finishAction(action.id, .refused(.badRequest))
            case .lost:
                let remaining = action.resendUntil - tools.uptime()
                guard remaining > 0 else { return finishAction(action.id, .lost) }
                actionTimers[action.id] = tools.after(remaining) { [weak self, id = action.id] in
                    self?.finishAction(id, .lost)
                }
            }
        }
    }

    private func resendActions() {
        for action in actions {
            let isRecent = tools.uptime() < action.resendUntil
            if action.epoch == epoch && isRecent { sendAction(action) } else { finishAction(action.id, .lost) }
        }
    }

    private func finishAction(_ id: String, _ result: ActionResult, _ data: JSONValue? = nil) {
        actionTimers.removeValue(forKey: id)?.cancel()
        guard let index = actions.firstIndex(where: { $0.id == id }) else { return }
        actions.remove(at: index).onEnd(result, data)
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
            store.writeJson(name, encodeConversation(cacheTail(conversation)))
        }
    }
}

extension Computer: LinkEvents {
    public func online(_ hello: Hello, at address: String) {
        onAddresses { afterGreeting($0, reachedAt: address, listed: hello.addresses) }
        greeted(hello, at: address)
        transfers.online(address, hello.transfer)
    }

    public func offline(_ status: LinkStatus) {
        var next = state
        next.status = status
        next.address = nil
        state = next
        transfers.offline()
        if status == .revoked { onRevoked() }
    }

    public func received(_ message: ComputerMessage) {
        switch message {
        case .sessions(let changed, let removed):
            sessionsChanged(changed, removed)
        case .entries(let session, let update):
            guard let key = state.sessions.first(where: { $0.session.id == session && !$0.isGone })?.key, openSessions.contains(key)
            else { return }
            let current = view(key).conversation
            if let current, current.gen == update.gen, current.rev >= update.rev { return }
            if let next = applyUpdate(current, update) {
                conversationChanged(key, next, update.entries)
            } else if view(key).state == .current {
                requestOpen(key)
            }
        case .progress(let session, let progress):
            guard let key = state.sessions.first(where: { $0.session.id == session && !$0.isGone })?.key, openSessions.contains(key)
            else { return }
            changeView(key) { $0.progress = progress }
        case .addressesChanged(let addresses):
            let reachedAt = state.address ?? ""
            onAddresses { afterListing($0, reachedAt: reachedAt, listed: addresses) }
        case .presentChanged(let present):
            state.isPresent = present
        case .accessChanged(let access):
            state.access = access
            saveSoon(computerFile)
        case .transfers(let items):
            transfers.received(items)
        case .response, .bye, .unknown:
            break
        }
    }
}

private extension CardAnswer {
    var isPlainRefusal: Bool { self == .decide(.deny, feedback: nil) }
}

private extension CardContent {
    var isPlan: Bool {
        if case .plan = self { true } else { false }
    }

    var isSetup: Bool {
        if case .setup = self { true } else { false }
    }
}

private extension Reply {
    var isNotFound: Bool {
        if case .failure(let error) = self { error.code == .notFound } else { false }
    }
}

/// Someone was faster, or the first try did arrive.
private func doneWhenGone(_ result: ActionResult) -> ActionResult {
    result == .refused(.notFound) ? .done : result
}

private func answer<Value: Sendable>(
    of result: ActionResult, _ data: JSONValue?, _ decode: (JSONValue?) -> Value, stopIn: (JSONValue?) -> Stop? = decodeStop
) -> Answer<Value> {
    if result != .done { return .failed(result) }
    if let stop = stopIn(data) { return .failed(.stopped(stop)) }
    return .got(decode(data))
}

private func isSameRecord(_ one: Session, _ other: Session) -> Bool {
    one.record != nil && one.record == other.record
}

private func newKey(_ session: Session, epoch: String) -> String {
    session.record ?? "\(epoch)/\(session.id)"
}
