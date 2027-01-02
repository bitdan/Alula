package io.github.bitdan.alula.sync

import io.github.bitdan.alula.connection.Cancellable
import io.github.bitdan.alula.connection.Channel
import io.github.bitdan.alula.connection.ConnectionTools
import io.github.bitdan.alula.connection.FetchEnd
import io.github.bitdan.alula.connection.FileMover
import io.github.bitdan.alula.connection.Link
import io.github.bitdan.alula.connection.LinkEvents
import io.github.bitdan.alula.connection.LinkOptions
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.connection.PictureFetcher
import io.github.bitdan.alula.connection.Reply
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.Archive
import io.github.bitdan.alula.protocol.ArchivePreview
import io.github.bitdan.alula.protocol.CardAnswer
import io.github.bitdan.alula.protocol.CardContent
import io.github.bitdan.alula.protocol.Changes
import io.github.bitdan.alula.protocol.ComputerMessage
import io.github.bitdan.alula.protocol.Decision
import io.github.bitdan.alula.protocol.Delivery
import io.github.bitdan.alula.protocol.Entry
import io.github.bitdan.alula.protocol.EntryImage
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.FileContent
import io.github.bitdan.alula.protocol.Folders
import io.github.bitdan.alula.protocol.IssueList
import io.github.bitdan.alula.protocol.IssueView
import io.github.bitdan.alula.protocol.HandOver
import io.github.bitdan.alula.protocol.HandOverKind
import io.github.bitdan.alula.protocol.Hello
import io.github.bitdan.alula.protocol.ImageLimits
import io.github.bitdan.alula.protocol.KnownEntries
import io.github.bitdan.alula.protocol.ModelOptions
import io.github.bitdan.alula.protocol.PictureSize
import io.github.bitdan.alula.protocol.Quota
import io.github.bitdan.alula.protocol.DesktopUpdate
import io.github.bitdan.alula.protocol.decodeDesktopUpdate
import io.github.bitdan.alula.protocol.Schedules
import io.github.bitdan.alula.protocol.SchedulePlan
import io.github.bitdan.alula.protocol.decodeSchedules
import io.github.bitdan.alula.protocol.PullDetail
import io.github.bitdan.alula.protocol.PullReady
import io.github.bitdan.alula.protocol.PullRequest
import io.github.bitdan.alula.protocol.PullRequests
import io.github.bitdan.alula.protocol.PullWords
import io.github.bitdan.alula.protocol.RemoteOperation
import io.github.bitdan.alula.protocol.Session
import io.github.bitdan.alula.protocol.SessionProgress
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.protocol.StartOptions
import io.github.bitdan.alula.protocol.Stop
import io.github.bitdan.alula.protocol.TaskOutput
import io.github.bitdan.alula.protocol.TreeCheck
import io.github.bitdan.alula.protocol.decodeArchive
import io.github.bitdan.alula.protocol.decodeArchivePreview
import io.github.bitdan.alula.protocol.decodeQuotas
import io.github.bitdan.alula.protocol.decodeChanges
import io.github.bitdan.alula.protocol.decodeCreated
import io.github.bitdan.alula.protocol.decodeDiff
import io.github.bitdan.alula.protocol.decodeEarlier
import io.github.bitdan.alula.protocol.decodeEntries
import io.github.bitdan.alula.protocol.decodeFile
import io.github.bitdan.alula.protocol.decodeFolders
import io.github.bitdan.alula.protocol.decodeHandOver
import io.github.bitdan.alula.protocol.decodeFullEntry
import io.github.bitdan.alula.protocol.decodeModelOptions
import io.github.bitdan.alula.protocol.decodePullDetail
import io.github.bitdan.alula.protocol.decodePullReady
import io.github.bitdan.alula.protocol.decodePullWords
import io.github.bitdan.alula.protocol.decodePulls
import io.github.bitdan.alula.protocol.decodeReverted
import io.github.bitdan.alula.protocol.decodeIssue
import io.github.bitdan.alula.protocol.decodeIssues
import io.github.bitdan.alula.protocol.decodeIssuesStop
import io.github.bitdan.alula.protocol.decodeStartOptions
import io.github.bitdan.alula.protocol.decodeStarted
import io.github.bitdan.alula.protocol.decodeStop
import io.github.bitdan.alula.protocol.decodeTaskOutput
import io.github.bitdan.alula.protocol.decodeTreeCheck
import java.util.Base64
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.json.JsonElement

/** [key] stays the same when the computer restarts and gives the session a new id. */
public data class LocalSession(
    val key: String,
    val session: Session,
    /** No longer on the computer. Listed only while something typed here was not sent. */
    val isGone: Boolean = false,
)

public enum class ViewState {
    Cached,
    Opening,

    /** The computer has confirmed the copy on this connection. */
    Current,
    Missing,
}

public data class ConversationView(
    val conversation: Conversation? = null,
    val state: ViewState = ViewState.Cached,
    val isLoadingEarlier: Boolean = false,
    /** How far the session is. Null until the computer has said so, and never kept for later. */
    val progress: SessionProgress? = null,
    /** The last question that was taken back. It is in the draft by then, but a text box on the screen has words of its own. */
    val returned: Returned? = null,
)

/** Not a data class: the same words taken back twice are two. */
public class Returned(public val question: String)

public data class ComputerState(
    val status: LinkStatus = LinkStatus.Connecting,
    val name: String = "",
    /** The address in use. Null while there is no connection. */
    val address: String? = null,
    val access: Access = Access.Read,
    /** Someone is using Alula on the computer, so this device need not call for attention. */
    val isPresent: Boolean = false,
    val sessions: List<LocalSession> = emptyList(),
    /** By session key, like [drafts]. */
    val conversations: Map<String, ConversationView> = emptyMap(),
    val drafts: Map<String, Draft> = emptyMap(),
    val outbox: List<OutgoingMessage> = emptyList(),
    val imageLimits: ImageLimits? = null,
    val canSeeArchive: Boolean = false,
    val canSeeFiles: Boolean = false,
    val canSeeProgress: Boolean = false,
    val canFinish: Boolean = false,
    val upload: Upload? = null,
    /** Cards answered here that the computer has not taken away yet. */
    val answeredCards: Set<String> = emptySet(),
)

/** What was put together but not sent. */
public data class Draft(
    val text: String = "",
    val quotes: List<String> = emptyList(),
    val images: List<LocalImage> = emptyList(),
) {
    val isEmpty: Boolean get() = text.isEmpty() && quotes.isEmpty() && images.isEmpty()
}

/** The [message] whose pictures are on their way, and how far they are, from 0 to 1. */
public data class Upload(val message: String, val progress: Double, val image: Int = 1, val fraction: Double = 0.0)

public sealed interface ActionResult {
    public data object Done : ActionResult

    /** Nothing was sent. */
    public data object Offline : ActionResult

    /** Sent, but nobody knows whether it was carried out. */
    public data object Lost : ActionResult

    public data class Refused(val code: ErrorCode) : ActionResult

    /** Not done, or not all of it: mostly something for the user to sort out. */
    public data class Stopped(val stop: Stop) : ActionResult
}

/** What was asked for, or why it is not there. */
public sealed interface Answer<out T> {
    public data class Got<T>(val value: T) : Answer<T>

    public data class Failed(val result: ActionResult) : Answer<Nothing>
}

private class PendingAction(
    val id: String,
    /** Null for what does not belong to a session. */
    val sessionKey: String?,
    val operation: (String) -> RemoteOperation,
    val epoch: String,
    val resendUntil: Long,
    val onEnd: (ActionResult, JsonElement?) -> Unit,
)

private class Awaited(val session: String, val timer: Cancellable, val onListed: (String?) -> Unit)

private const val SAVE_DELAY = 1500L

/** Resending an old "stop" could stop a later answer, so an action is given up after this long. */
private const val ACTION_RESENT_WITHIN = 30_000L

/** A new session may be listed a moment after the answer that names it. */
private const val LISTED_WITHIN = 5000L

/** The computer keeps pictures for a while only. Sending them again must end some time. */
private const val MAX_IMAGE_LOSSES = 3

/** Stands for the session key in the draft of a new chat. Only its pictures are kept there, and only while it is put together. */
public const val NEW_CHAT: String = ""

private const val COMPUTER = "computer"
private const val OUTBOX = "outbox"
private const val DRAFTS = "drafts"
private const val CONVERSATION = "conversation/"

/** Everything this app knows about one paired computer, kept in step with it. */
public class Computer(
    options: LinkOptions,
    name: String,
    private val store: Store,
    files: FileStore,
    private val tools: ConnectionTools,
    /** The computer has removed this device. Everything about it must be deleted. */
    private val onRevoked: () -> Unit,
) {
    private val mutableState = MutableStateFlow(ComputerState(name = name))
    private val link = Link(options, tools, object : LinkEvents {
        override fun online(hello: Hello, address: String) {
            onAddresses { afterGreeting(it, address, hello.addresses) }
            greeted(hello, address)
        }

        override fun received(message: ComputerMessage) = receive(message)

        override fun offline(status: LinkStatus) {
            update { it.copy(status = status, address = null) }
            transfers.offline()
            if (status == LinkStatus.Revoked) onRevoked()
        }
    })

    /** Text and files, apart from the conversations. */
    public val transfers: Transfers = Transfers(
        store,
        files,
        tools,
        FileMover(options.computerKey, options.device, tools),
        FileMover(options.computerKey, options.device, tools),
        { operation, onReply -> link.request(operation, onReply = onReply) },
        { onChange() },
    )
    private var epoch = ""
    private var canReuse = false
    private val openSessions = LinkedHashSet<String>()
    private val pendingOpens = mutableMapOf<String, Any>()
    private val actions = LinkedHashMap<String, PendingAction>()
    private val actionTimers = mutableMapOf<String, Cancellable>()
    private val saveTimers = LinkedHashMap<String, Cancellable>()
    private val images = ImageStore(store)
    private val pictures = PictureCache(store)
    private val pictureFetcher = PictureFetcher(options.computerKey, options.device, tools)

    /** Who waits for a picture that is on its way, by its id and size. */
    private val pictureWaiters = HashMap<Pair<String, PictureSize>, PictureLoad>()

    /** How often the computer had lost the pictures of a message by the time it was sent. */
    private val lostImages = HashMap<String, Int>()
    private val awaited = mutableListOf<Awaited>()

    /** Cards whose answer is still on its way. */
    private val answering = HashSet<String>()
    private var isDestroyed = false

    internal var onChange: () -> Unit = {}

    /** The computer said where it can be reached. Gets what to make of the addresses known so far. */
    internal var onAddresses: (change: (List<KnownAddress>) -> List<KnownAddress>) -> Unit = {}

    public val state: StateFlow<ComputerState> = mutableState.asStateFlow()

    /** Shows what this device remembers. Call before [start]. */
    public fun restore() {
        store.readJson(COMPUTER)?.let(::decodeComputer)?.let { saved ->
            epoch = saved.epoch
            update { it.copy(name = saved.name, access = saved.access, imageLimits = saved.imageLimits, sessions = saved.sessions) }
        }
        val outbox = store.readJson(OUTBOX)?.let(::decodeOutbox).orEmpty().filter { it.state != SendState.Delivered }
        val drafts = store.readJson(DRAFTS)?.let(::decodeDrafts).orEmpty() - NEW_CHAT
        update { it.copy(outbox = outbox, drafts = drafts) }
        images.restore()
        pictures.restore()
        dropUnusedImages()
        transfers.restore()
    }

    /** [channel] is a connection that pairing already opened. */
    public fun start(channel: Channel? = null): Unit = link.start(channel)

    public fun stop() {
        link.stop()
        closePictures()
        transfers.stop()
        saveAll()
    }

    /** Stops for good and deletes the local copy. */
    public fun destroy() {
        isDestroyed = true
        link.stop()
        closePictures()
        transfers.destroy()
        saveTimers.values.forEach(Cancellable::cancel)
        saveTimers.clear()
        actions.values.toList().forEach { finishAction(it, ActionResult.Lost) }
        awaited.toList().forEach { stopWaiting(it, null) }
        openSessions.clear()
        update { it.copy(sessions = emptyList(), conversations = emptyMap(), drafts = emptyMap(), outbox = emptyList()) }
        store.destroy()
    }

    public fun retryNow(): Unit = link.retryNow()

    /** For the next time it connects. */
    internal fun setAddresses(addresses: List<String>) {
        link.addresses = addresses
    }

    public fun setForeground(isForeground: Boolean, keepAlive: Boolean = false) {
        // The system may end the app at any time from now on.
        if (!isForeground) {
            saveAll()
            transfers.saveNow()
        }
        link.setForeground(isForeground, keepAlive)
    }

    public fun setNetwork(hasNetwork: Boolean): Unit = link.setNetwork(hasNetwork)

    // --- Conversations

    /** Keeps a conversation in step until [closeSession]. Works offline, from the local copy. */
    public fun openSession(key: String) {
        openSessions.add(key)
        if (view(key).conversation == null) {
            val cached = store.readJson(CONVERSATION + key)?.let(::decodeConversation)?.let(::validatedCache)
            changeView(key) { it.copy(conversation = cached) }
        }
        requestOpen(key)
    }

    public fun closeSession(key: String) {
        if (!openSessions.remove(key)) return
        pendingOpens.remove(key)
        val session = session(key)
        if (isOnline && session != null) link.request(RemoteOperation.SessionClose(session.id))
        if (view(key).state != ViewState.Missing) changeView(key) { it.copy(state = ViewState.Cached, isLoadingEarlier = false, progress = null) }
        changeView(key) { it.copy(conversation = it.conversation?.let { current -> cacheTail(current) }) }
        dropEmptyGone()
    }

    public fun loadEarlier(key: String) {
        val view = view(key)
        val conversation = view.conversation ?: return
        val session = session(key) ?: return
        val before = conversation.entries.firstOrNull()?.id ?: return
        if (!conversation.more || view.state != ViewState.Current || view.isLoadingEarlier) return
        changeView(key) { it.copy(isLoadingEarlier = true) }
        link.request(RemoteOperation.SessionBefore(session.id, conversation.gen, before)) { reply ->
            changeView(key) { current ->
                val earlier = (reply as? Reply.Success)?.let { decodeEarlier(it.data) }
                val extended = if (earlier == null) current.conversation else current.conversation?.let { applyEarlier(it, conversation.gen, earlier) }
                current.copy(conversation = extended, isLoadingEarlier = false)
            }
            if (reply.isNotFound) requestOpen(key)
        }
    }

    /** The whole of an entry that was cut, or null. Kept apart: later additions continue the cut one. */
    public fun fetchEntry(key: String, entry: String, onResult: (Entry?) -> Unit) {
        val conversation = view(key).conversation
        val session = session(key)
        if (conversation == null || session == null) return onResult(null)
        link.request(RemoteOperation.EntryGet(session.id, conversation.gen, entry)) { reply ->
            onResult((reply as? Reply.Success)?.let { decodeFullEntry(it.data) })
            if (reply.isNotFound) requestOpen(key)
        }
    }

    // --- Pictures

    /** A picture that is on this device already, or null. */
    public fun keptPicture(image: EntryImage.Here, size: PictureSize): ByteArray? = localPicture(image, size)

    /** A picture that [entry] lists. What is on this device needs no connection. [onResult] is called once. */
    public fun getPicture(key: String, entry: String, image: EntryImage.Here, size: PictureSize,
        progress: ((Int) -> Unit)? = null, onResult: (PictureResult) -> Unit) {
        localPicture(image, size)?.let { return onResult(PictureResult.Got(it)) }
        val address = state.value.address
        if (!isOnline || address == null) return onResult(PictureResult.Offline)
        val session = session(key)
        val gen = view(key).conversation?.gen
        // Those of another message can be asked for only once the computer has it.
        if (session == null || gen == null || view(key).state != ViewState.Current) return onResult(PictureResult.Failed)
        val wanted = image.id to size
        pictureWaiters[wanted]?.let { return it.join(progress, onResult) }
        val load = PictureLoad()
        load.join(progress, onResult)
        pictureWaiters[wanted] = load
        val ask = RemoteOperation.MediaGet(session.id, gen, entry, image.id, size)
        pictureFetcher.fetch(address, ask, load::report) { end ->
            val result = when (end) {
                is FetchEnd.Fetched -> {
                    val valid = size != PictureSize.Full || (end.data.size.toLong() == image.bytes && pictureId(end.data) == image.id)
                    if (!valid) PictureResult.Failed else {
                        if (!isDestroyed) pictures.add(image.id, size, end.data)
                        PictureResult.Got(end.data)
                    }
                }
                is FetchEnd.Missing -> PictureResult.Missing(end.why)
                FetchEnd.Refused, FetchEnd.Interrupted -> PictureResult.Failed
            }
            pictureWaiters.remove(wanted)?.finish(result)
        }
    }

    /** The whole one will do for a small one. One that was sent from here is here from the start. */
    private fun localPicture(image: EntryImage.Here, size: PictureSize): ByteArray? {
        pictures.read(image.id, size)?.let { return it }
        if (size == PictureSize.Thumb) pictures.read(image.id, PictureSize.Full)?.let { return it }
        val unsent = state.value.outbox.asSequence().flatMap { it.images }.find { it.picture.id == image.id }
        return unsent?.let { images.read(it.id) }
    }

    /** What was sent stays to be looked at, and need not come back from the computer. */
    private fun keepPictures(sent: List<LocalImage>) = sent.forEach { image ->
        images.read(image.id)?.let { pictures.add(image.picture.id, PictureSize.Full, it) }
    }

    private fun closePictures() {
        pictureFetcher.close()
        val waiting = pictureWaiters.values.toList()
        pictureWaiters.clear()
        waiting.forEach { it.finish(PictureResult.Offline) }
    }

    // --- Messages

    public fun setDraft(key: String, text: String): Unit = changeDraft(key) { it.copy(text = text) }

    public fun addQuote(key: String, text: String) {
        if (text.isNotBlank()) changeDraft(key) { it.copy(quotes = it.quotes + text.trim()) }
    }

    public fun removeQuote(key: String, index: Int): Unit =
        changeDraft(key) { it.copy(quotes = it.quotes.filterIndexed { other, _ -> other != index }) }

    /** Adds pictures to the draft, as many as one message may have. False when one could not be kept. */
    public fun addImages(key: String, prepared: List<PreparedImage>): Boolean {
        if (isDestroyed) return false
        val limit = state.value.imageLimits?.count ?: 0
        var isKept = true
        for (one in prepared) {
            if (state.value.drafts[key]?.images.orEmpty().size >= limit) break
            val image = keepImage(one)
            if (image == null) isKept = false else changeDraft(key) { it.copy(images = it.images + image) }
        }
        // Unlike the text, nobody else remembers these.
        saveNow(DRAFTS)
        dropUnusedImages()
        return isKept
    }

    private fun keepImage(one: PreparedImage): LocalImage? {
        val image = LocalImage(
            tools.createId(),
            one.data.size,
            Base64.getEncoder().encodeToString(one.thumbnail),
            EntryImage.Here(pictureId(one.data), one.width, one.height, one.data.size.toLong()),
        )
        return image.takeIf { images.add(it.id, one.data) }
    }

    /** Recheck the destination after preparing the files. Never replace a draft, even temporarily. */
    public fun forwardMessage(key: String, text: String, prepared: List<PreparedImage>): Boolean {
        if (isDestroyed || state.value.access == Access.Read || session(key) == null || text.isBlank()) return false
        val limits = state.value.imageLimits
        if (prepared.isNotEmpty() && (limits == null || prepared.size > limits.count || prepared.any { it.data.size > limits.bytes })) return false
        val kept = prepared.map {
            keepImage(it) ?: run {
                dropUnusedImages()
                return false
            }
        }
        return sendMessage(key, text, images = kept)
    }

    public fun removeImage(key: String, id: String) {
        changeDraft(key) { draft -> draft.copy(images = draft.images.filter { it.id != id }) }
        saveNow(DRAFTS)
        dropUnusedImages()
    }

    /** With its quotes and pictures. */
    public fun deleteDraft(key: String) {
        changeDraft(key) { Draft() }
        saveNow(DRAFTS)
        dropUnusedImages()
    }

    /** Sends the draft with [text] as it is now. Every message needs words: [forImages] stands in when there are only pictures. */
    public fun sendDraft(key: String, text: String, delivery: Delivery, forImages: String) {
        val draft = state.value.drafts[key] ?: Draft()
        val whole = composeMessage(draft.quotes, text).ifEmpty { if (draft.images.isEmpty()) return else forImages }
        // The message is saved before the draft is gone.
        if (!sendMessage(key, whole, delivery, draft.images)) return
        changeDraft(key) { Draft() }
        saveNow(DRAFTS)
    }

    private fun changeDraft(key: String, change: (Draft) -> Draft) {
        if (isDestroyed) return
        val draft = change(state.value.drafts[key] ?: Draft())
        update { it.copy(drafts = if (draft.isEmpty) it.drafts - key else it.drafts + (key to draft)) }
        saveSoon(DRAFTS)
        if (draft.isEmpty) dropEmptyGone()
    }

    public fun sendMessage(key: String, text: String, delivery: Delivery = Delivery.Queue, images: List<LocalImage> = emptyList()): Boolean {
        if (isDestroyed) return false
        val message = OutgoingMessage(tools.createId(), key, text, delivery, tools.now(), images = images)
        update { it.copy(outbox = it.outbox + message) }
        if (!persistOutbox()) {
            fail(message.id, SendFailure.Storage)
            return false
        }
        flushOutbox()
        return true
    }

    // Cache writes are best effort. A message may only leave after the exact snapshot is durable.
    private fun persistOutbox(): Boolean {
        val bytes = encodeOutbox(state.value.outbox).toString().toByteArray()
        store.write(OUTBOX, bytes)
        return bytes.contentEquals(store.read(OUTBOX))
    }

    /** Trying again is a new message with a new id: the old one was answered, or may have arrived. */
    public fun retryMessage(id: String) {
        val message = state.value.outbox.find { it.id == id } ?: return
        if (message.state != SendState.Failed && message.state != SendState.Unsure) return
        val previous = state.value.outbox
        val retry = OutgoingMessage(tools.createId(), message.sessionKey, message.text, message.delivery, tools.now(), images = message.images)
        update { it.copy(outbox = previous.filter { item -> item.id != id } + retry) }
        if (!persistOutbox()) {
            update { it.copy(outbox = previous) }
            return
        }
        flushOutbox()
    }

    public fun discardMessage(id: String) {
        update { state -> state.copy(outbox = state.outbox.filter { it.id != id }) }
        saveNow(OUTBOX)
        dropUnusedImages()
        dropEmptyGone()
    }

    // --- Actions. Not kept while offline: a stop or an approval is meant for now, not for later.

    public fun stopTurn(key: String, onResult: (ActionResult) -> Unit = {}): Unit =
        // Nothing runs any more in a session that is gone.
        act(key, { onResult(if (it == ActionResult.Refused(ErrorCode.NotFound)) ActionResult.Done else it) }, RemoteOperation::TurnStop)

    /** Stops one background task, and nothing else. The computer says later how it ended. */
    public fun stopTask(key: String, task: String, onResult: (ActionResult) -> Unit = {}): Unit =
        // It ended by itself first.
        act(key, { onResult(if (it == ActionResult.Refused(ErrorCode.AlreadyHandled)) ActionResult.Done else it) }) { RemoteOperation.TaskStop(it, task) }

    public fun sendNextQueued(key: String, onResult: (ActionResult) -> Unit = {}): Unit = act(key, onResult, RemoteOperation::QueueNext)

    public fun markSeen(key: String): Unit = act(key, {}, RemoteOperation::SessionSeen)

    public fun setMuted(key: String, isMuted: Boolean, onResult: (ActionResult) -> Unit = {}): Unit =
        act(key, onResult) { RemoteOperation.SessionMute(it, isMuted) }

    public fun setMode(key: String, mode: String, onResult: (ActionResult) -> Unit = {}): Unit =
        act(key, onResult) { RemoteOperation.ModeSet(it, mode) }

    /** What is null stays as it is. */
    public fun setModel(key: String, model: String?, effort: String?, onResult: (ActionResult) -> Unit = {}): Unit =
        act(key, onResult) { RemoteOperation.ModelSet(it, model, effort) }

    /** Once for each card, however often it is called: until the computer says no, the first answer counts. */
    public fun answerCard(key: String, card: String, answer: CardAnswer, onResult: (ActionResult) -> Unit = {}) {
        if (card in state.value.answeredCards) return
        val isSetup = session(key)?.cards.orEmpty().any { it.id == card && it.content is CardContent.Setup }
        answering += card
        update { it.copy(answeredCards = it.answeredCards + card) }
        act(key, { result ->
            answering -= card
            // Someone answered it on the computer first. That is as good as done.
            val isSettled = result == ActionResult.Done || result == ActionResult.Refused(ErrorCode.AlreadyHandled)
            // Refusing a setup command takes the session away, whoever did it.
            val isDone = isSettled || isSetup && result == ActionResult.Refused(ErrorCode.NotFound)
            // Some agents keep a plan open when it is refused without a comment, so it stays answerable.
            val mayStay = answer.isPlainRefusal && session(key)?.cards.orEmpty().any { it.id == card && it.content is CardContent.Plan }
            if (!isDone || mayStay) update { it.copy(answeredCards = it.answeredCards - card) }
            onResult(if (isDone) ActionResult.Done else result)
        }) { RemoteOperation.AnswerCard(it, card, answer) }
    }

    /** Takes the pictures of [NEW_CHAT] along. The result is the key of the new session, listed and ready to be opened. */
    public fun startSession(chat: RemoteOperation.SessionStart, onResult: (Answer<String>) -> Unit) {
        val pictures = state.value.drafts[NEW_CHAT]?.images.orEmpty()
        startWith(pictures, chat.copy(images = pictures.map { it.id }), 0, onResult)
    }

    private fun startWith(pictures: List<LocalImage>, chat: RemoteOperation.SessionStart, losses: Int, onResult: (Answer<String>) -> Unit) {
        if (!isOnline) return onResult(Answer.Failed(ActionResult.Offline))
        uploadForStart(pictures) { failure ->
            if (failure != null) return@uploadForStart onResult(Answer.Failed(failure))
            if (chat.reuse != null && (!canReuse || state.value.sessions.none { !it.isGone && it.session.id == chat.reuse && it.session.project?.path == chat.project && it.session.branch != null })) {
                return@uploadForStart onResult(Answer.Failed(ActionResult.Refused(ErrorCode.NotPossible)))
            }
            perform(null, { chat }) { result, data ->
                val isMissing = result == ActionResult.Refused(ErrorCode.ImageMissing)
                if (isMissing && losses < MAX_IMAGE_LOSSES) return@perform startWith(pictures, chat, losses + 1, onResult)
                if (result == ActionResult.Done && decodeStop(data) == null && pictures.isNotEmpty()) {
                    keepPictures(pictures)
                    deleteDraft(NEW_CHAT)
                }
                started(result, data, onResult)
            }
        }
    }

    /** [onEnd] gets why they did not all arrive, or null. Nothing was started then, so the user may simply try again. */
    private fun uploadForStart(pictures: List<LocalImage>, onEnd: (ActionResult?) -> Unit) {
        val image = pictures.firstOrNull() ?: return onEnd(null)
        val data = images.read(image.id) ?: return onEnd(ActionResult.Refused(ErrorCode.ImageMissing))
        val request = { operation: RemoteOperation, onReply: (Reply) -> Unit -> link.request(operation, onReply = onReply) }
        val isCancelled = { state.value.drafts[NEW_CHAT]?.images.orEmpty().none { it.id == image.id } }
        ImageUpload(image.id, data, request, isCancelled, {}) { end ->
            when (end) {
                UploadEnd.Done -> uploadForStart(pictures.drop(1), onEnd)
                UploadEnd.Cancelled, UploadEnd.Interrupted -> onEnd(ActionResult.Offline)
                is UploadEnd.Refused -> onEnd(ActionResult.Refused(end.code))
            }
        }.start()
    }

    /** Goes on with another agent, in a new session that has the history. */
    public fun carrySession(key: String, agent: String, onResult: (Answer<String>) -> Unit): Unit =
        perform(key, { RemoteOperation.SessionCarry(it, agent) }) { result, data -> started(result, data, onResult) }

    /** Leaves this session as it is, and opens a new one with everything up to [entry], the last answer of a turn. */
    public fun forkSession(key: String, entry: String, onResult: (Answer<String>) -> Unit) {
        val gen = view(key).conversation?.gen ?: return onResult(Answer.Failed(ActionResult.Refused(ErrorCode.NotFound)))
        perform(key, { RemoteOperation.SessionFork(it, gen, entry) }) { result, data -> started(result, data, onResult) }
    }

    /** Like [forkSession] after its last answer, but the session need not be open. */
    public fun forkWhole(key: String, onResult: (Answer<String>) -> Unit): Unit =
        perform(key, { RemoteOperation.SessionFork(it) }) { result, data -> started(result, data, onResult) }

    // --- Managing sessions. What is archived has no key: its record names it.

    public fun setPinned(key: String, isPinned: Boolean, onResult: (ActionResult) -> Unit = {}): Unit =
        act(key, onResult) { RemoteOperation.SessionPin(it, isPinned) }

    public fun setUnread(key: String, isUnread: Boolean, onResult: (ActionResult) -> Unit = {}): Unit =
        act(key, onResult) { RemoteOperation.SessionUnread(it, isUnread) }

    /** An empty name brings back the title it had by itself. */
    public fun renameSession(key: String, name: String, onResult: (ActionResult) -> Unit = {}): Unit =
        act(key, onResult) { RemoteOperation.SessionRename(it, name) }

    /**
     * What was not sent stays, for when it is brought back. Unless [isWarned], it is refused with
     * [ErrorCode.BackgroundRunning] when that would stop background tasks.
     */
    public fun archiveSession(key: String, isWarned: Boolean, onResult: (ActionResult) -> Unit = {}): Unit = act(key, { result ->
        val end = doneWhenGone(result)
        if (end == ActionResult.Done) leave(key)
        onResult(end)
    }) { RemoteOperation.SessionArchive(it, isWarned) }

    /** Also drops what was not sent. [forever]: the agent's own copy goes as well. [isWarned]: as in [archiveSession]. */
    public fun deleteSession(key: String, forever: Boolean, isWarned: Boolean, onResult: (ActionResult) -> Unit = {}): Unit = act(key, { result ->
        val end = doneWhenGone(result)
        if (end == ActionResult.Done) {
            dropUnsent(key)
            leave(key)
        }
        onResult(end)
    }) { RemoteOperation.SessionDelete(it, forever, isWarned) }

    public fun getArchive(onResult: (Answer<Archive>) -> Unit): Unit = ask(RemoteOperation.ArchiveList, onResult, ::decodeArchive)

    public fun previewArchived(record: String, onResult: (Answer<ArchivePreview>) -> Unit): Unit =
        ask(RemoteOperation.ArchivePreview(record), onResult, ::decodeArchivePreview)

    public fun desktopUpdate(action: String, target: String, onResult: (Answer<DesktopUpdate>) -> Unit): Unit =
        ask(RemoteOperation.DesktopUpdate(action, target), onResult, ::decodeDesktopUpdate)

    public fun schedules(action: String, id: String?, plan: SchedulePlan?, onResult: (Answer<Schedules>) -> Unit): Unit =
        ask(RemoteOperation.Schedule(action, id, plan), onResult, ::decodeSchedules)

    /** What is left of each account on the computer. */
    public fun getQuotas(onResult: (Answer<List<Quota>>) -> Unit): Unit = ask(RemoteOperation.QuotaGet, onResult, ::decodeQuotas)

    /** How many bytes the pictures take that are kept here. */
    public val pictureBytes: Long get() = pictures.used

    /** Shown again, they are fetched again. */
    public fun clearPictures(): Unit = pictures.clear()

    /** The result is the key of the session, listed again. */
    public fun restoreArchived(record: String, onResult: (Answer<String>) -> Unit): Unit =
        perform(null, { RemoteOperation.ArchiveRestore(record) }) { result, data -> started(result, data, onResult) }

    public fun deleteArchived(record: String, forever: Boolean, onResult: (ActionResult) -> Unit = {}): Unit =
        perform(null, { RemoteOperation.ArchiveDelete(record, forever) }) { result, _ ->
            val end = doneWhenGone(result)
            if (end == ActionResult.Done) {
                state.value.sessions.filter { it.isGone && it.session.record == record }.forEach { dropUnsent(it.key) }
                dropEmptyGone()
            }
            onResult(end)
        }

    /** Someone was faster, or the first try did arrive. */
    private fun doneWhenGone(result: ActionResult) = if (result == ActionResult.Refused(ErrorCode.NotFound)) ActionResult.Done else result

    private fun dropUnsent(key: String) {
        update { state -> state.copy(drafts = state.drafts - key, outbox = state.outbox.filter { it.sessionKey != key }) }
        saveNow(DRAFTS)
        saveNow(OUTBOX)
        dropUnusedImages()
    }

    /** The user is done with it, so it does not stay open to say that it is gone. The computer may take it off the list later. */
    private fun leave(key: String) {
        openSessions -= key
        if (session(key) == null) update { it.copy(conversations = it.conversations - key) } else changeView(key) { it.copy(state = ViewState.Cached, progress = null) }
        dropEmptyGone()
    }

    private fun started(result: ActionResult, data: JsonElement?, onResult: (Answer<String>) -> Unit) {
        if (result != ActionResult.Done) return onResult(Answer.Failed(result))
        decodeStop(data)?.let { return onResult(Answer.Failed(ActionResult.Stopped(it))) }
        var waiting: Awaited? = null
        val timer = tools.after(LISTED_WITHIN) { waiting?.let { stopWaiting(it, null) } }
        waiting = Awaited(decodeStarted(data), timer) { key -> onResult(if (key == null) Answer.Failed(ActionResult.Lost) else Answer.Got(key)) }
        awaited += waiting
        checkAwaited()
    }

    private fun checkAwaited() = awaited.toList().forEach { one ->
        state.value.sessions.find { it.session.id == one.session && !it.isGone }?.let { stopWaiting(one, it.key) }
    }

    private fun stopWaiting(one: Awaited, key: String?) {
        if (!awaited.remove(one)) return
        one.timer.cancel()
        one.onListed(key)
    }

    // --- Finishing. What was looked at has a mark, and only that is acted on.

    /** Whether a pull request can be opened for the branch of the session, and what it would be. */
    public fun preparePull(key: String, onResult: (Answer<PullReady>) -> Unit): Unit =
        askAbout(key, RemoteOperation::PullReady, onResult, ::decodePullReady)

    /** Lets an agent write the title and the description. Takes a while. */
    public fun writePull(key: String, mark: String, onResult: (Answer<PullWords>) -> Unit): Unit =
        askAbout(key, { RemoteOperation.PullWrite(it, mark) }, onResult, ::decodePullWords)

    /** Pushes the branch and opens the pull request. [ActionResult.Lost]: nobody knows, so look again before trying again. */
    public fun createPull(key: String, order: PullOrder, onResult: (Answer<PullRequest>) -> Unit): Unit =
        perform(key, { RemoteOperation.PullCreate(it, order.mark, order.title, order.body, order.base, order.isDraft) }) { result, data ->
            onResult(answerOf(result, data, ::decodeCreated))
        }

    /** The checks and opinions of a pull request of this session, by its address. */
    public fun getPullDetail(key: String, url: String, onResult: (Answer<PullDetail>) -> Unit): Unit =
        askAbout(key, { RemoteOperation.PullChecks(it, url) }, onResult, ::decodePullDetail)

    /** What the agent would get. Show it before [sendHandOver]. */
    public fun prepareHandOver(key: String, mark: String, what: HandOverKind, onResult: (Answer<HandOver>) -> Unit): Unit =
        askAbout(key, { RemoteOperation.PullHand(it, mark, what) }, onResult, ::decodeHandOver)

    public fun sendHandOver(key: String, hand: String, onResult: (ActionResult) -> Unit): Unit = act(key, onResult) { RemoteOperation.PullSend(it, hand) }

    /** Goes back to before the question [entry], which returns to the draft, in front of what is there. Files stay as they are. */
    public fun revertSession(key: String, entry: String, onResult: (ActionResult) -> Unit) {
        val gen = view(key).conversation?.gen ?: return onResult(ActionResult.Refused(ErrorCode.NotFound))
        perform(key, { RemoteOperation.SessionRevert(it, gen, entry) }) { result, data ->
            val question = decodeReverted(data)
            if (result == ActionResult.Done && question.isNotEmpty()) {
                changeDraft(key) { it.copy(text = joinDraft(question, it.text)) }
                saveNow(DRAFTS)
                if (key in openSessions) changeView(key) { it.copy(returned = Returned(question)) }
            }
            onResult(result)
        }
    }

    /** What would be lost with the worktree of the session. */
    public fun checkTree(key: String, onResult: (Answer<TreeCheck>) -> Unit): Unit = askAbout(key, RemoteOperation::TreeCheck, onResult, ::decodeTreeCheck)

    /** Also drops what was not sent. The sessions in it leave the list. */
    public fun removeTree(key: String, mark: String, deletesBranch: Boolean, onResult: (ActionResult) -> Unit): Unit =
        perform(key, { RemoteOperation.TreeRemove(it, mark, deletesBranch) }) { result, data ->
            val end = doneWhenGone((answerOf(result, data, {}) as? Answer.Failed)?.result ?: result)
            if (end == ActionResult.Done || end is ActionResult.Stopped && end.stop.why.isRemoved) {
                dropUnsent(key)
                leave(key)
            }
            onResult(end)
        }

    // --- Questions. Asking again does no harm, so they are not repeated on the next connection.

    public fun getModelOptions(key: String, onResult: (Answer<ModelOptions>) -> Unit): Unit =
        askAbout(key, RemoteOperation::SessionOptions, onResult, ::decodeModelOptions)

    public fun getChanges(key: String, onResult: (Answer<Changes>) -> Unit): Unit = askAbout(key, RemoteOperation::ChangesList, onResult, ::decodeChanges)

    /** What was changed in a file, with its [path] as [getChanges] lists it. */
    public fun getDiff(key: String, path: String, onResult: (Answer<FileContent>) -> Unit): Unit =
        askAbout(key, { RemoteOperation.ChangesDiff(it, path) }, onResult, ::decodeDiff)

    /** A file in the folder of the session. */
    public fun readFile(key: String, path: String, onResult: (Answer<FileContent>) -> Unit): Unit =
        askAbout(key, { RemoteOperation.FileRead(it, path) }, onResult, ::decodeFile)

    /** The last part of what a background task wrote. [known] comes back when nothing was added to it. */
    public fun getTaskOutput(key: String, task: String, known: TaskOutput?, onResult: (Answer<TaskOutput>) -> Unit): Unit =
        askAbout(key, { RemoteOperation.TaskOutputGet(it, task, known?.mark) }, onResult) { decodeTaskOutput(it, known) }

    public fun getPulls(key: String, onResult: (Answer<PullRequests>) -> Unit): Unit = askAbout(key, RemoteOperation::PullList, onResult, ::decodePulls)

    public fun getStartOptions(onResult: (Answer<StartOptions>) -> Unit): Unit = ask(RemoteOperation.StartOptions, { answer ->
        if (answer is Answer.Got) canReuse = answer.value.canReuse
        onResult(answer)
    }, ::decodeStartOptions)

    /** Without a path, the top: the home folder and the drives. */
    public fun getFolders(path: String?, onResult: (Answer<Folders>) -> Unit): Unit = ask(RemoteOperation.FolderList(path), onResult, ::decodeFolders)

    /** Asks GitHub, which can take a while. Empty words to [search] for bring the latest. */
    public fun getIssues(project: String, repo: String?, search: String, onResult: (Answer<IssueList>) -> Unit): Unit =
        ask(RemoteOperation.IssueList(project, repo, search.trim().ifEmpty { null }), onResult, ::decodeIssues, ::decodeIssuesStop)

    /** [issue] is a number, `#7` or a link. */
    public fun getIssue(project: String, repo: String?, issue: String, onResult: (Answer<IssueView>) -> Unit): Unit =
        ask(RemoteOperation.IssueGet(project, repo, issue.trim()), onResult, ::decodeIssue)

    private fun <T> askAbout(key: String, operation: (String) -> RemoteOperation, onResult: (Answer<T>) -> Unit, decode: (JsonElement?) -> T) {
        if (!isOnline) return onResult(Answer.Failed(ActionResult.Offline))
        val session = session(key) ?: return onResult(Answer.Failed(ActionResult.Refused(ErrorCode.NotFound)))
        ask(operation(session.id), onResult, decode)
    }

    private fun <T> ask(
        operation: RemoteOperation,
        onResult: (Answer<T>) -> Unit,
        decode: (JsonElement?) -> T,
        stopIn: (JsonElement?) -> Stop? = ::decodeStop,
    ) {
        if (!isOnline) return onResult(Answer.Failed(ActionResult.Offline))
        link.request(operation) { reply ->
            onResult(
                when (reply) {
                    is Reply.Success -> answerOf(ActionResult.Done, reply.data, decode, stopIn)
                    is Reply.Failure -> Answer.Failed(ActionResult.Refused(reply.error.code))
                    Reply.TooLong -> Answer.Failed(ActionResult.Refused(ErrorCode.BadRequest))
                    Reply.Lost -> Answer.Failed(ActionResult.Lost)
                },
            )
        }
    }

    // --- Internals

    private val isOnline get() = state.value.status == LinkStatus.Online

    private fun session(key: String): Session? = state.value.sessions.find { it.key == key && !it.isGone }?.session

    private fun view(key: String): ConversationView = state.value.conversations[key] ?: ConversationView()

    private fun changeView(key: String, change: (ConversationView) -> ConversationView) {
        if (isDestroyed) return
        update { it.copy(conversations = it.conversations + (key to change(view(key)))) }
    }

    private fun update(change: (ComputerState) -> ComputerState) {
        mutableState.value = change(mutableState.value)
        onChange()
    }

    private fun greeted(hello: Hello, address: String) {
        confirm(state.value.outbox.filter { it.epoch != null && it.id in hello.accepted }.mapTo(HashSet()) { it.id })
        val isSameRun = hello.epoch == epoch
        val previous = state.value.sessions
        val sessions = hello.sessions.map { session ->
            val known = previous.find { (isSameRun && !it.isGone && it.session.id == session.id) || isSameRecord(it.session, session) }
            LocalSession(known?.key ?: newKey(session, hello.epoch), session)
        }
        // The tasks in it are known by numbers that begin again with every run, and with every id.
        val sameProgress = sessions.filter { now -> isSameRun && hello.canSeeProgress && previous.any { it.key == now.key && it.session.id == now.session.id } }
            .mapTo(HashSet()) { it.key }
        epoch = hello.epoch
        canReuse = false
        val kept = sessions.mapTo(HashSet()) { it.key }
        val left = previous.filter { it.key !in kept }
        // Online first: opening and sending below depend on it.
        update { state ->
            state.copy(
                status = LinkStatus.Online,
                address = address,
                name = hello.computer.name.ifEmpty { state.name },
                access = hello.access,
                isPresent = hello.present,
                imageLimits = hello.images,
                canSeeArchive = hello.canSeeArchive,
                canSeeFiles = hello.canSeeFiles,
                canSeeProgress = hello.canSeeProgress,
                canFinish = hello.canFinish,
                // An answer still on its way is sent again below. Until then the card must not be answered twice.
                answeredCards = answering.toSet(),
                sessions = sessions + withUnsent(left),
                conversations = state.conversations.mapValues { (key, view) ->
                    view.copy(state = ViewState.Cached, isLoadingEarlier = false, progress = view.progress?.takeIf { key in sameProgress })
                },
                outbox = afterReconnect(state.outbox, hello.epoch, tools.now(), hello.rejected),
            )
        }
        forget(left)
        confirmQueued(sessions)
        saveNow(COMPUTER)
        saveNow(OUTBOX)
        openSessions.toList().forEach { requestOpen(it) }
        resendActions()
        checkAwaited()
        flushOutbox()
        transfers.online(address, hello.transfer)
    }

    private fun receive(message: ComputerMessage) {
        when (message) {
            is ComputerMessage.Sessions -> sessionsChanged(message.changed, message.removed)
            is ComputerMessage.Entries -> {
                val key = state.value.sessions.find { it.session.id == message.session && !it.isGone }?.key
                if (key == null || key !in openSessions) return
                val current = view(key).conversation
                val next = applyUpdate(current, message.update)
                if (next != null && next === current) return
                if (next != null) conversationChanged(key, next, message.update.entries)
                else if (view(key).state == ViewState.Current) requestOpen(key)
            }
            is ComputerMessage.Progress -> {
                val key = state.value.sessions.find { it.session.id == message.session && !it.isGone }?.key
                if (key != null && key in openSessions) changeView(key) { it.copy(progress = message.progress) }
            }
            is ComputerMessage.AddressesChanged -> onAddresses { afterListing(it, state.value.address.orEmpty(), message.addresses) }
            is ComputerMessage.PresentChanged -> update { it.copy(isPresent = message.present) }
            is ComputerMessage.Transfers -> transfers.received(message.items)
            is ComputerMessage.AccessChanged -> {
                update { it.copy(access = message.access) }
                saveSoon(COMPUTER)
            }
            else -> Unit
        }
    }

    private fun sessionsChanged(changed: List<Session>, removed: List<String>) {
        val incoming = changed.associateByTo(LinkedHashMap()) { it.id }
        val sessions = mutableListOf<LocalSession>()
        val left = mutableListOf<LocalSession>()
        val reopened = mutableListOf<String>()
        for (known in state.value.sessions) {
            if (!known.isGone && known.session.id !in removed) {
                sessions += incoming.remove(known.session.id)?.let { LocalSession(known.key, it) } ?: known
                continue
            }
            // Opened on the computer, a session out of its history comes back under another id.
            val same = incoming.values.find { isSameRecord(known.session, it) }
            if (same == null) {
                left += known
                continue
            }
            incoming.remove(same.id)
            reopened += known.key
            sessions += LocalSession(known.key, same)
        }
        for (session in incoming.values) {
            val key = newKey(session, epoch)
            // Back after all, for example because deleting it failed.
            if (key in openSessions) reopened += key
            sessions += LocalSession(key, session)
        }
        val cards = sessions.flatMapTo(HashSet(answering)) { local -> local.session.cards.map { it.id } }
        update { it.copy(sessions = sessions + withUnsent(left), answeredCards = it.answeredCards intersect cards) }
        checkAwaited()
        confirmQueued(sessions)
        forget(left)
        reopened.filter { it in openSessions }.forEach { key ->
            changeView(key) { it.copy(progress = null) }
            requestOpen(key)
        }
        saveSoon(COMPUTER)
    }

    private fun hasUnsent(key: String): Boolean =
        key in state.value.drafts || state.value.outbox.any { it.sessionKey == key && it.state != SendState.Delivered }

    /** What stays listed of sessions that left the computer: the ones with something unsent. */
    private fun withUnsent(left: List<LocalSession>): List<LocalSession> = left.filter { hasUnsent(it.key) }.map {
        val session = it.session.copy(state = SessionState.Idle, since = null, cards = emptyList(), queue = emptyList(), held = false)
        LocalSession(it.key, session, isGone = true)
    }

    private fun dropEmptyGone() {
        val empty = state.value.sessions.filter { it.isGone && !hasUnsent(it.key) && it.key !in openSessions }
        if (empty.isEmpty()) return
        update { it.copy(sessions = it.sessions - empty.toSet()) }
        forget(empty)
        saveSoon(COMPUTER)
    }

    /** Deletes the local copy of sessions that left the computer, except where something is unsent. */
    private fun forget(left: List<LocalSession>) {
        val keys = left.map { it.key }.filterNot(::hasUnsent)
        if (keys.isEmpty()) return
        // One that never started leaves nothing to look at, so it does not even stay open.
        for ((key, session) in left) {
            if (session.record == null && key in keys && view(key).conversation?.entries.isNullOrEmpty()) openSessions -= key
        }
        val (open, closed) = keys.partition { it in openSessions }
        for (key in open) changeView(key) { it.copy(state = ViewState.Missing, progress = null) }
        for (key in keys) {
            saveTimers.remove(CONVERSATION + key)?.cancel()
            store.remove(CONVERSATION + key)
        }
        // What is left in the outbox was delivered.
        update { state -> state.copy(conversations = state.conversations - closed.toSet(), outbox = state.outbox.filter { it.sessionKey !in closed }) }
        saveSoon(OUTBOX)
    }

    private fun requestOpen(key: String, full: Boolean = false) {
        val session = session(key)
        if (!isOnline || session == null || key !in openSessions) return
        val baseline = view(key).conversation?.let { KnownEntries(it.gen, it.rev) }
        val known = baseline?.takeIf { !full && it.gen.isNotBlank() && it.rev >= 0 }
        val request = Any()
        pendingOpens[key] = request
        // Those the computer already had when it was asked are covered by its answer.
        val covered = state.value.outbox.filter { it.sessionKey == key && it.state == SendState.Delivered }.mapTo(HashSet()) { it.id }
        changeView(key) { it.copy(state = ViewState.Opening) }
        link.request(RemoteOperation.SessionOpen(session.id, known, state.value.canSeeProgress)) { reply ->
            if (pendingOpens[key] !== request) return@request
            pendingOpens.remove(key)
            if (key !in openSessions || this.session(key)?.id != session.id) return@request
            when (reply) {
                is Reply.Success -> {
                    val update = decodeEntries(reply.data)
                    val current = view(key).conversation
                    if (current?.gen != baseline?.gen ||
                        (current != null && current.rev != baseline?.rev && current.gen == update.gen && current.rev > update.rev)
                    ) return@request requestOpen(key)
                    val opened = applyOpened(if (known == null) null else current, update)
                    if (opened == null) {
                        // Retry once without a cursor, keeping the readable copy until a valid reset arrives.
                        changeView(key) { it.copy(state = ViewState.Cached) }
                        if (known != null) requestOpen(key, full = true)
                    } else {
                        changeView(key) { it.copy(state = ViewState.Current) }
                        confirm(covered)
                        conversationChanged(key, opened, update.entries)
                    }
                }
                is Reply.Failure -> changeView(key) { it.copy(state = if (reply.isNotFound) ViewState.Missing else ViewState.Cached) }
                else -> Unit
            }
        }
    }

    private fun conversationChanged(key: String, conversation: Conversation, changed: List<Entry>) {
        changeView(key) { it.copy(conversation = conversation) }
        confirm(changed.mapNotNullTo(HashSet()) { it.sent })
        saveSoon(CONVERSATION + key)
    }

    private fun confirmQueued(sessions: List<LocalSession>) =
        confirm(sessions.flatMapTo(HashSet()) { local -> local.session.queue.mapNotNull { it.sent } })

    /** The computer's own copy of these messages is there, so they no longer need showing. */
    private fun confirm(ids: Set<String>) {
        val arrived = state.value.outbox.filter { it.id in ids }
        if (arrived.isEmpty()) return
        update { state -> state.copy(outbox = state.outbox.filter { it.id !in ids }) }
        arrived.filter { it.state != SendState.Delivered }.forEach { keepPictures(it.images) }
        saveNow(OUTBOX)
        dropUnusedImages()
    }

    private fun dropUnusedImages() {
        val unsent = state.value.outbox.filter { it.state != SendState.Delivered }.map { it.images }
        images.keepOnly((state.value.drafts.values.map { it.images } + unsent).flatten().mapTo(HashSet()) { it.id })
    }

    private fun flushOutbox() {
        while (isOnline) {
            val message = nextToSend(state.value.outbox, state.value.upload?.message, epoch) ?: return
            val session = session(message.sessionKey)
            if (session == null) {
                fail(message.id, SendFailure.SessionGone)
                continue
            }
            if (needsUpload(message, epoch)) {
                update { it.copy(upload = Upload(message.id, 0.0)) }
                uploadFrom(message, 0, epoch)
                continue
            }
            // Saved as sent before it is sent: if the app dies in between, it must not go out twice.
            update { state -> state.copy(outbox = state.outbox.map {
                if (it.id == message.id) it.copy(state = SendState.Sent, epoch = epoch) else it
            }) }
            if (!persistOutbox()) {
                if (message.epoch == null) fail(message.id, SendFailure.Storage)
                else changeMessage(message.id) { it.copy(state = SendState.Unsure) }
                continue
            }
            deliver(message, session.id)
        }
    }

    /** The message stays `Waiting` meanwhile: a lost connection or a closed app only means starting over. */
    private fun uploadFrom(message: OutgoingMessage, index: Int, uploadedTo: String) {
        val image = message.images.getOrNull(index)
        if (image == null) {
            // Now it needs no upload any more, and is next in line.
            changeMessage(message.id) { it.copy(uploadedTo = uploadedTo) }
            return uploadEnded()
        }
        val data = images.read(image.id)
        if (data == null) {
            fail(message.id, SendFailure.ImageLost)
            return uploadEnded()
        }
        val before = message.images.take(index).sumOf { it.size }
        val total = message.images.sumOf { it.size }.toDouble()
        val request = { operation: RemoteOperation, onReply: (Reply) -> Unit -> link.request(operation, onReply = onReply) }
        val isCancelled = { state.value.outbox.none { it.id == message.id } }
        val onProgress = { sent: Int ->
            val upload = Upload(message.id, (before + sent) / total, index + 1, sent.toDouble() / data.size)
            update { it.copy(upload = upload) }
        }
        if (index > 0) onProgress(0)
        ImageUpload(image.id, data, request, isCancelled, onProgress) { end ->
            when (end) {
                UploadEnd.Done -> uploadFrom(message, index + 1, uploadedTo)
                UploadEnd.Cancelled -> uploadEnded()
                // The next greeting starts it again.
                UploadEnd.Interrupted -> update { it.copy(upload = null) }
                is UploadEnd.Refused -> {
                    fail(message.id, if (end.code == ErrorCode.BadRequest) SendFailure.ImageRefused else SendFailure.Refused(end.code))
                    uploadEnded()
                }
            }
        }.start()
    }

    private fun uploadEnded() {
        update { it.copy(upload = null) }
        flushOutbox()
    }

    private fun deliver(message: OutgoingMessage, session: String) {
        val operation = RemoteOperation.MessageSend(session, message.text, message.delivery, message.images.map { it.id })
        link.request(operation, message.id) { reply ->
            when (reply) {
                is Reply.Success -> {
                    changeMessage(message.id) { it.copy(state = SendState.Delivered) }
                    keepPictures(message.images)
                    dropUnusedImages()
                }
                is Reply.Failure -> refused(message.id, reply.error.code)
                Reply.TooLong -> fail(message.id, SendFailure.TooLong)
                // It stays as sent, and the next greeting decides what to do with it.
                Reply.Lost -> Unit
            }
        }
    }

    private fun refused(id: String, code: ErrorCode) {
        val losses = lostImages[id] ?: 0
        if (code != ErrorCode.ImageMissing || losses >= MAX_IMAGE_LOSSES) return fail(id, SendFailure.Refused(code))
        lostImages[id] = losses + 1
        // Not carried out, so the same id may be used again once the pictures are back.
        changeMessage(id) { it.copy(state = SendState.Waiting, epoch = null, uploadedTo = null) }
        flushOutbox()
    }

    private fun fail(id: String, failure: SendFailure) = changeMessage(id) { it.copy(state = SendState.Failed, failure = failure) }

    private fun changeMessage(id: String, change: (OutgoingMessage) -> OutgoingMessage) {
        update { state -> state.copy(outbox = state.outbox.map { if (it.id == id) change(it) else it }) }
        saveNow(OUTBOX)
    }

    private fun act(key: String, onResult: (ActionResult) -> Unit, operation: (String) -> RemoteOperation) =
        perform(key, operation) { result, _ -> onResult(result) }

    /** [operation] gets the id of the session, or nothing when [key] is null. */
    private fun perform(key: String?, operation: (String) -> RemoteOperation, onEnd: (ActionResult, JsonElement?) -> Unit) {
        if (!isOnline) return onEnd(ActionResult.Offline, null)
        val action = PendingAction(tools.createId(), key, operation, epoch, tools.uptime() + ACTION_RESENT_WITHIN, onEnd)
        actions[action.id] = action
        sendAction(action)
    }

    private fun sendAction(action: PendingAction) {
        // Only the wait for reconnection is bounded. An in-flight request can take longer.
        actionTimers.remove(action.id)?.cancel()
        val session = action.sessionKey?.let { session(it) ?: return finishAction(action, ActionResult.Refused(ErrorCode.NotFound)) }
        link.request(action.operation(session?.id.orEmpty()), action.id) { reply ->
            when (reply) {
                is Reply.Success -> finishAction(action, ActionResult.Done, reply.data)
                is Reply.Failure -> finishAction(action, ActionResult.Refused(reply.error.code))
                Reply.TooLong -> finishAction(action, ActionResult.Refused(ErrorCode.BadRequest))
                Reply.Lost -> {
                    val remaining = action.resendUntil - tools.uptime()
                    if (remaining <= 0) {
                        finishAction(action, ActionResult.Lost)
                    } else {
                        actionTimers[action.id] = tools.after(remaining) { finishAction(action, ActionResult.Lost) }
                    }
                }
            }
        }
    }

    private fun resendActions() {
        for (action in actions.values.toList()) {
            val isRecent = tools.uptime() < action.resendUntil
            if (action.epoch == epoch && isRecent) sendAction(action) else finishAction(action, ActionResult.Lost)
        }
    }

    private fun finishAction(action: PendingAction, result: ActionResult, data: JsonElement? = null) {
        actionTimers.remove(action.id)?.cancel()
        if (actions.remove(action.id) != null) action.onEnd(result, data)
    }

    // --- Saving

    /** What waits to be saved. */
    public fun saveAll(): Unit = saveTimers.keys.toList().forEach(::saveNow)

    private fun saveSoon(name: String) {
        if (isDestroyed || name in saveTimers) return
        saveTimers[name] = tools.after(SAVE_DELAY) { saveNow(name) }
    }

    private fun saveNow(name: String) {
        saveTimers.remove(name)?.cancel()
        if (isDestroyed) return
        val state = state.value
        when (name) {
            COMPUTER -> store.writeJson(name, encodeComputer(epoch, state))
            OUTBOX -> store.writeJson(name, encodeOutbox(state.outbox))
            DRAFTS -> store.writeJson(name, encodeDrafts(state.drafts))
            else -> view(name.removePrefix(CONVERSATION)).conversation?.let {
                store.writeJson(name, encodeConversation(cacheTail(it)))
            }
        }
    }
}

private fun <T> answerOf(
    result: ActionResult,
    data: JsonElement?,
    decode: (JsonElement?) -> T,
    stopIn: (JsonElement?) -> Stop? = ::decodeStop,
): Answer<T> {
    if (result != ActionResult.Done) return Answer.Failed(result)
    return stopIn(data)?.let { Answer.Failed(ActionResult.Stopped(it)) } ?: Answer.Got(decode(data))
}

private val CardAnswer.isPlainRefusal: Boolean
    get() = this is CardAnswer.Decide && decision == Decision.Deny && feedback == null

private val Reply.isNotFound: Boolean get() = this is Reply.Failure && error.code == ErrorCode.NotFound

private fun isSameRecord(one: Session, other: Session): Boolean = one.record != null && one.record == other.record

private fun newKey(session: Session, epoch: String): String = session.record ?: "$epoch/${session.id}"
