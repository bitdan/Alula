package io.github.bitdan.alula.sync

import io.github.bitdan.alula.connection.Cancellable
import io.github.bitdan.alula.connection.Channel
import io.github.bitdan.alula.connection.ConnectionTools
import io.github.bitdan.alula.connection.Link
import io.github.bitdan.alula.connection.LinkEvents
import io.github.bitdan.alula.connection.LinkOptions
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.connection.Reply
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.ComputerMessage
import io.github.bitdan.alula.protocol.Delivery
import io.github.bitdan.alula.protocol.Entry
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.Hello
import io.github.bitdan.alula.protocol.KnownEntries
import io.github.bitdan.alula.protocol.RemoteOperation
import io.github.bitdan.alula.protocol.Session
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.protocol.decodeEarlier
import io.github.bitdan.alula.protocol.decodeEntries
import io.github.bitdan.alula.protocol.decodeFullEntry
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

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
)

public data class ComputerState(
    val status: LinkStatus = LinkStatus.Connecting,
    val name: String = "",
    val access: Access = Access.Read,
    /** Someone is using Alula on the computer, so this device need not call for attention. */
    val isPresent: Boolean = false,
    val sessions: List<LocalSession> = emptyList(),
    /** By session key, like [drafts]. */
    val conversations: Map<String, ConversationView> = emptyMap(),
    /** What was typed but not sent. */
    val drafts: Map<String, String> = emptyMap(),
    val outbox: List<OutgoingMessage> = emptyList(),
)

public sealed interface ActionResult {
    public data object Done : ActionResult

    /** Nothing was sent. */
    public data object Offline : ActionResult

    /** Sent, but nobody knows whether it was carried out. */
    public data object Lost : ActionResult

    public data class Refused(val code: ErrorCode) : ActionResult
}

private class PendingAction(
    val id: String,
    val sessionKey: String,
    val operation: (String) -> RemoteOperation,
    val epoch: String,
    val startedAt: Long,
    val onResult: (ActionResult) -> Unit,
)

private const val CACHED_ENTRIES = 50
private const val SAVE_DELAY = 1500L

/** Resending an old "stop" could stop a later answer, so an action is given up after this long. */
private const val ACTION_RESENT_WITHIN = 30_000L

private const val COMPUTER = "computer"
private const val OUTBOX = "outbox"
private const val DRAFTS = "drafts"
private const val CONVERSATION = "conversation/"

/** Everything this app knows about one paired computer, kept in step with it. */
public class Computer(
    options: LinkOptions,
    name: String,
    private val store: Store,
    private val tools: ConnectionTools,
    /** The computer has removed this device. Everything about it must be deleted. */
    private val onRevoked: () -> Unit,
) {
    private val mutableState = MutableStateFlow(ComputerState(name = name))
    private val link = Link(options, tools, object : LinkEvents {
        override fun online(hello: Hello) = greeted(hello)

        override fun received(message: ComputerMessage) = receive(message)

        override fun offline(status: LinkStatus) {
            update { it.copy(status = status) }
            if (status == LinkStatus.Revoked) onRevoked()
        }
    })
    private var epoch = ""
    private val openSessions = LinkedHashSet<String>()
    private val actions = LinkedHashMap<String, PendingAction>()
    private val saveTimers = LinkedHashMap<String, Cancellable>()
    private var isDestroyed = false

    public val state: StateFlow<ComputerState> = mutableState.asStateFlow()

    /** Shows what this device remembers. Call before [start]. */
    public fun restore() {
        store.readJson(COMPUTER)?.let(::decodeComputer)?.let { saved ->
            epoch = saved.epoch
            update { it.copy(name = saved.name, access = saved.access, sessions = saved.sessions) }
        }
        val outbox = store.readJson(OUTBOX)?.let(::decodeOutbox).orEmpty().filter { it.state != SendState.Delivered }
        val drafts = store.readJson(DRAFTS)?.let(::decodeDrafts).orEmpty()
        update { it.copy(outbox = outbox, drafts = drafts) }
    }

    /** [channel] is a connection that pairing already opened. */
    public fun start(channel: Channel? = null): Unit = link.start(channel)

    public fun stop() {
        link.stop()
        saveAll()
    }

    /** Stops for good and deletes the local copy. */
    public fun destroy() {
        isDestroyed = true
        link.stop()
        saveTimers.values.forEach(Cancellable::cancel)
        saveTimers.clear()
        actions.values.toList().forEach { finishAction(it, ActionResult.Lost) }
        openSessions.clear()
        update { it.copy(sessions = emptyList(), conversations = emptyMap(), drafts = emptyMap(), outbox = emptyList()) }
        store.destroy()
    }

    public fun retryNow(): Unit = link.retryNow()

    public fun setForeground(isForeground: Boolean, keepAlive: Boolean = false) {
        // The system may end the app at any time from now on.
        if (!isForeground) saveAll()
        link.setForeground(isForeground, keepAlive)
    }

    public fun setNetwork(hasNetwork: Boolean): Unit = link.setNetwork(hasNetwork)

    // --- Conversations

    /** Keeps a conversation in step until [closeSession]. Works offline, from the local copy. */
    public fun openSession(key: String) {
        openSessions.add(key)
        if (view(key).conversation == null) {
            val cached = store.readJson(CONVERSATION + key)?.let(::decodeConversation)
            changeView(key) { it.copy(conversation = cached) }
        }
        requestOpen(key)
    }

    public fun closeSession(key: String) {
        openSessions.remove(key)
        val session = session(key)
        if (isOnline && session != null) link.request(RemoteOperation.SessionClose(session.id))
        if (view(key).state != ViewState.Missing) changeView(key) { it.copy(state = ViewState.Cached, isLoadingEarlier = false) }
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

    // --- Messages

    public fun setDraft(key: String, text: String) {
        if (isDestroyed) return
        update { it.copy(drafts = if (text.isEmpty()) it.drafts - key else it.drafts + (key to text)) }
        saveSoon(DRAFTS)
        if (text.isEmpty()) dropEmptyGone()
    }

    public fun sendMessage(key: String, text: String, delivery: Delivery = Delivery.Queue) {
        if (isDestroyed) return
        val message = OutgoingMessage(tools.createId(), key, text, delivery, tools.now())
        update { it.copy(outbox = it.outbox + message) }
        saveNow(OUTBOX)
        flushOutbox()
    }

    /** Trying again is a new message with a new id: the old one was answered, or may have arrived. */
    public fun retryMessage(id: String) {
        val message = state.value.outbox.find { it.id == id } ?: return
        if (message.state != SendState.Failed && message.state != SendState.Unsure) return
        update { state -> state.copy(outbox = state.outbox.filter { it.id != id }) }
        sendMessage(message.sessionKey, message.text, message.delivery)
    }

    public fun discardMessage(id: String) {
        update { state -> state.copy(outbox = state.outbox.filter { it.id != id }) }
        saveNow(OUTBOX)
        dropEmptyGone()
    }

    // --- Actions. Not kept while offline: a stop is meant for now, not for later.

    public fun stopTurn(key: String, onResult: (ActionResult) -> Unit = {}): Unit = act(key, onResult, RemoteOperation::TurnStop)

    public fun sendNextQueued(key: String, onResult: (ActionResult) -> Unit = {}): Unit = act(key, onResult, RemoteOperation::QueueNext)

    public fun markSeen(key: String): Unit = act(key, {}, RemoteOperation::SessionSeen)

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
    }

    private fun greeted(hello: Hello) {
        val isSameRun = hello.epoch == epoch
        val previous = state.value.sessions
        val sessions = hello.sessions.map { session ->
            val known = previous.find { (isSameRun && !it.isGone && it.session.id == session.id) || isSameRecord(it.session, session) }
            LocalSession(known?.key ?: newKey(session, hello.epoch), session)
        }
        epoch = hello.epoch
        val kept = sessions.mapTo(HashSet()) { it.key }
        val left = previous.filter { it.key !in kept }
        // Online first: opening and sending below depend on it.
        update { state ->
            state.copy(
                status = LinkStatus.Online,
                name = hello.computer.name.ifEmpty { state.name },
                access = hello.access,
                isPresent = hello.present,
                sessions = sessions + withUnsent(left),
                conversations = state.conversations.mapValues { it.value.copy(state = ViewState.Cached, isLoadingEarlier = false) },
                outbox = afterReconnect(state.outbox, hello.epoch, tools.now()),
            )
        }
        forget(left)
        confirmQueued(sessions)
        saveNow(COMPUTER)
        saveNow(OUTBOX)
        openSessions.toList().forEach(::requestOpen)
        resendActions()
        flushOutbox()
    }

    private fun receive(message: ComputerMessage) {
        when (message) {
            is ComputerMessage.Sessions -> sessionsChanged(message.changed, message.removed)
            is ComputerMessage.Entries -> {
                val key = state.value.sessions.find { it.session.id == message.session && !it.isGone }?.key
                if (key == null || key !in openSessions) return
                val next = applyUpdate(view(key).conversation, message.update)
                if (next != null) conversationChanged(key, next, message.update.entries)
                else if (view(key).state == ViewState.Current) requestOpen(key)
            }
            is ComputerMessage.PresentChanged -> update { it.copy(isPresent = message.present) }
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
        val renumbered = mutableListOf<String>()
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
            renumbered += known.key
            sessions += LocalSession(known.key, same)
        }
        incoming.values.mapTo(sessions) { LocalSession(newKey(it, epoch), it) }
        update { it.copy(sessions = sessions + withUnsent(left)) }
        confirmQueued(sessions)
        forget(left)
        renumbered.filter { it in openSessions }.forEach(::requestOpen)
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
        val (open, closed) = keys.partition { it in openSessions }
        for (key in open) changeView(key) { it.copy(state = ViewState.Missing) }
        for (key in keys) {
            saveTimers.remove(CONVERSATION + key)?.cancel()
            store.remove(CONVERSATION + key)
        }
        // What is left in the outbox was delivered.
        update { state -> state.copy(conversations = state.conversations - closed.toSet(), outbox = state.outbox.filter { it.sessionKey !in closed }) }
        saveSoon(OUTBOX)
    }

    private fun requestOpen(key: String) {
        val session = session(key)
        if (!isOnline || session == null || key !in openSessions) return
        val conversation = view(key).conversation
        // Those the computer already had when it was asked are covered by its answer.
        val covered = state.value.outbox.filter { it.sessionKey == key && it.state == SendState.Delivered }.mapTo(HashSet()) { it.id }
        changeView(key) { it.copy(state = ViewState.Opening) }
        link.request(RemoteOperation.SessionOpen(session.id, conversation?.let { KnownEntries(it.gen, it.rev) })) { reply ->
            if (key !in openSessions) return@request
            when (reply) {
                is Reply.Success -> {
                    val update = decodeEntries(reply.data)
                    val opened = applyOpened(view(key).conversation, update)
                    if (opened == null) {
                        // Without a copy the answer is always the whole end, unless the computer is broken.
                        val hadCopy = view(key).conversation != null
                        changeView(key) { it.copy(conversation = null, state = ViewState.Cached) }
                        if (hadCopy) requestOpen(key)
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
        if (state.value.outbox.none { it.id in ids }) return
        update { state -> state.copy(outbox = state.outbox.filter { it.id !in ids }) }
        saveNow(OUTBOX)
    }

    private fun flushOutbox() {
        while (isOnline) {
            val message = state.value.outbox.find { it.state == SendState.Waiting } ?: return
            val session = session(message.sessionKey)
            if (session == null) {
                changeMessage(message.id) { it.copy(state = SendState.Failed, failure = SendFailure.SessionGone) }
                continue
            }
            // Saved as sent before it is sent: if the app dies in between, it must not go out twice.
            changeMessage(message.id) { it.copy(state = SendState.Sent, epoch = epoch) }
            deliver(message, session.id)
        }
    }

    private fun deliver(message: OutgoingMessage, session: String) {
        link.request(RemoteOperation.MessageSend(session, message.text, message.delivery), message.id) { reply ->
            when (reply) {
                is Reply.Success -> changeMessage(message.id) { it.copy(state = SendState.Delivered) }
                is Reply.Failure -> fail(message.id, SendFailure.Refused(reply.error.code))
                Reply.TooLong -> fail(message.id, SendFailure.TooLong)
                // It stays as sent, and the next greeting decides what to do with it.
                Reply.Lost -> Unit
            }
        }
    }

    private fun fail(id: String, failure: SendFailure) = changeMessage(id) { it.copy(state = SendState.Failed, failure = failure) }

    private fun changeMessage(id: String, change: (OutgoingMessage) -> OutgoingMessage) {
        update { state -> state.copy(outbox = state.outbox.map { if (it.id == id) change(it) else it }) }
        saveNow(OUTBOX)
    }

    private fun act(key: String, onResult: (ActionResult) -> Unit, operation: (String) -> RemoteOperation) {
        if (!isOnline) return onResult(ActionResult.Offline)
        val action = PendingAction(tools.createId(), key, operation, epoch, tools.uptime(), onResult)
        actions[action.id] = action
        sendAction(action)
    }

    private fun sendAction(action: PendingAction) {
        val session = session(action.sessionKey) ?: return finishAction(action, ActionResult.Refused(ErrorCode.NotFound))
        link.request(action.operation(session.id), action.id) { reply ->
            when (reply) {
                is Reply.Success -> finishAction(action, ActionResult.Done)
                is Reply.Failure -> finishAction(action, ActionResult.Refused(reply.error.code))
                Reply.TooLong -> finishAction(action, ActionResult.Refused(ErrorCode.BadRequest))
                Reply.Lost -> tools.after(ACTION_RESENT_WITHIN) { finishAction(action, ActionResult.Lost) }
            }
        }
    }

    private fun resendActions() {
        for (action in actions.values.toList()) {
            val isRecent = tools.uptime() - action.startedAt < ACTION_RESENT_WITHIN
            if (action.epoch == epoch && isRecent) sendAction(action) else finishAction(action, ActionResult.Lost)
        }
    }

    private fun finishAction(action: PendingAction, result: ActionResult) {
        if (actions.remove(action.id) != null) action.onResult(result)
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
                store.writeJson(name, encodeConversation(trim(it, CACHED_ENTRIES)))
            }
        }
    }
}

private val Reply.isNotFound: Boolean get() = this is Reply.Failure && error.code == ErrorCode.NotFound

private fun isSameRecord(one: Session, other: Session): Boolean = one.record != null && one.record == other.record

private fun newKey(session: Session, epoch: String): String = session.record ?: "$epoch/${session.id}"
