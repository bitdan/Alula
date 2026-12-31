package io.github.bitdan.alula.notify

import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.CardContent
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.protocol.TransferContent
import io.github.bitdan.alula.sync.ComputerState
import io.github.bitdan.alula.sync.LocalSession
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.PairedComputers
import io.github.bitdan.alula.sync.PairedWatcher

public enum class NoticeKind { Asking, Failed, Done }

/** A session on one of the computers. */
public data class SessionPlace(val computer: String, val session: String)

/** There is one for each session at most: a new one takes the place of the old one. */
public data class SessionNotice(
    val place: SessionPlace,
    val kind: NoticeKind,
    val agent: String,
    val title: String,
    /** What it waits for, when it waits for something. */
    val card: CardContent?,
)

/** What a computer has sent that the user has not seen yet. One for each computer. */
public data class ReceivedNotice(val computer: String, val name: String, val latest: TransferContent, val count: Int)

public interface NoticeSink {
    public fun show(notice: SessionNotice)

    public fun withdraw(place: SessionPlace)

    public fun show(notice: ReceivedNotice)

    public fun withdrawReceived(computer: String)
}

/** What the user has in front of them. Nobody has to be told about that. */
public sealed interface InView {
    /** The list of the sessions, which says it all. */
    public data object Everything : InView

    public data class Only(val place: SessionPlace) : InView

    /** What went between this device and a computer. */
    public data class Chat(val computer: String) : InView

    /** The app is in the background. */
    public data object Nothing : InView
}

/** Decides what to tell the user, from the sessions as they are now. */
public class Notifier(private val paired: PairedComputers, private val sink: NoticeSink) : PairedWatcher {
    private data class News(val kind: NoticeKind, val cards: List<String>, val resultAt: Long?)

    /** What was told already, or was in view. */
    private val known = HashMap<SessionPlace, News>()
    private val shown = LinkedHashSet<SessionPlace>()

    /** What arrived last from each computer, of all that was told or in view. */
    private val told = HashMap<String, Long>()
    private val shownReceived = LinkedHashSet<String>()
    private var inView: InView = InView.Everything

    public fun setInView(inView: InView) {
        this.inView = inView
        shown.filter(::isInView).forEach(::withdraw)
        shownReceived.filter(::isChatInView).forEach(::withdrawReceived)
        paired.state.value.computers.forEach(::changed)
    }

    override fun changed(computer: PairedComputer) {
        lookAtReceived(computer)
        val state = computer.computer.state.value
        // Without a connection these are the sessions from before it broke.
        if (state.status != LinkStatus.Online) return
        val places = state.sessions.map { local ->
            SessionPlace(computer.id, local.key).also { look(it, local, state.isPresent) }
        }
        dropAll(computer.id, places.toSet())
    }

    override fun removed(id: String) {
        told -= id
        withdrawReceived(id)
        dropAll(id, emptySet())
    }

    /** Whoever sends something from the computer sits in front of it, so that does not matter here. */
    private fun lookAtReceived(computer: PairedComputer) {
        val id = computer.id
        val seen = paired.state.value.seenReceived[id] ?: 0
        val unseen = computer.computer.transfers.state.value.received.filter { it.receivedOrder > seen }
        val latest = unseen.maxByOrNull { it.receivedOrder } ?: return withdrawReceived(id)
        if (latest.receivedOrder <= (told[id] ?: 0)) return
        told[id] = latest.receivedOrder
        if (isChatInView(id) || !paired.state.value.settings.notifiesReceived) return
        shownReceived += id
        sink.show(ReceivedNotice(id, computer.computer.state.value.name, latest.item.content, unseen.size))
    }

    private fun isChatInView(computer: String) = inView == InView.Everything || inView == InView.Chat(computer)

    private fun withdrawReceived(computer: String) {
        if (shownReceived.remove(computer)) sink.withdrawReceived(computer)
    }

    private fun look(place: SessionPlace, local: LocalSession, isPresent: Boolean) {
        val session = local.session
        val kind = if (local.isGone || session.muted) null else kindOf(session.state)
        if (kind == null) {
            known -= place
            withdraw(place)
            return
        }
        val news = News(kind, session.cards.map { it.id }, session.resultAt.takeUnless { kind == NoticeKind.Asking })
        if (known[place] == news) return
        // Whatever is still shown is about something else that is over.
        withdraw(place)
        val isInView = isInView(place)
        // Someone at the computer sees it there. If they leave without dealing with it, it is told then.
        if (!isInView && isPresent && kind != NoticeKind.Done) return
        known[place] = news
        if (isInView || isPresent || (kind == NoticeKind.Done && (session.quietDone || !paired.state.value.settings.notifiesDone))) return
        shown += place
        sink.show(SessionNotice(place, kind, session.agent, session.title, session.cards.firstOrNull()?.content))
    }

    private fun isInView(place: SessionPlace) = when (val inView = inView) {
        InView.Everything -> true
        InView.Nothing, is InView.Chat -> false
        is InView.Only -> inView.place == place
    }

    private fun dropAll(computer: String, except: Set<SessionPlace>) {
        for (place in known.keys + shown) {
            if (place.computer != computer || place in except) continue
            known -= place
            withdraw(place)
        }
    }

    private fun withdraw(place: SessionPlace) {
        if (shown.remove(place)) sink.withdraw(place)
    }
}

private fun kindOf(state: SessionState) = when (state) {
    SessionState.Asking -> NoticeKind.Asking
    SessionState.Failed -> NoticeKind.Failed
    SessionState.Done -> NoticeKind.Done
    SessionState.Preparing, SessionState.Running, SessionState.Idle -> null
}

/** An agent is at work and may need the user soon: worth keeping the device awake for. */
public fun isBusy(state: ComputerState): Boolean =
    state.status == LinkStatus.Online && state.sessions.any { it.session.state == SessionState.Running || it.session.state == SessionState.Preparing }
