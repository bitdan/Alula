package io.github.bitdan.alula.notify

import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.CardContent
import io.github.bitdan.alula.protocol.SessionState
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

public interface NoticeSink {
    public fun show(notice: SessionNotice)

    public fun withdraw(place: SessionPlace)
}

/** What the user has in front of them. Nobody has to be told about that. */
public sealed interface InView {
    /** The list of the sessions, which says it all. */
    public data object Everything : InView

    public data class Only(val place: SessionPlace) : InView

    /** The app is in the background. */
    public data object Nothing : InView
}

/** Decides what to tell the user, from the sessions as they are now. */
public class Notifier(private val paired: PairedComputers, private val sink: NoticeSink) : PairedWatcher {
    private data class News(val kind: NoticeKind, val cards: List<String>)

    /** What was told already, or was in view. */
    private val known = HashMap<SessionPlace, News>()
    private val shown = LinkedHashSet<SessionPlace>()
    private var inView: InView = InView.Everything

    public fun setInView(inView: InView) {
        this.inView = inView
        shown.filter(::isInView).forEach(::withdraw)
        paired.state.value.computers.forEach(::changed)
    }

    override fun changed(computer: PairedComputer) {
        val state = computer.computer.state.value
        // Without a connection these are the sessions from before it broke.
        if (state.status != LinkStatus.Online) return
        val places = state.sessions.map { local ->
            SessionPlace(computer.id, local.key).also { look(it, local, state.isPresent) }
        }
        dropAll(computer.id, places.toSet())
    }

    override fun removed(id: String): Unit = dropAll(id, emptySet())

    private fun look(place: SessionPlace, local: LocalSession, isPresent: Boolean) {
        val session = local.session
        val kind = if (local.isGone || session.muted) null else kindOf(session.state)
        if (kind == null) {
            known -= place
            withdraw(place)
            return
        }
        val news = News(kind, session.cards.map { it.id })
        if (known[place] == news) return
        // Whatever is still shown is about something else that is over.
        withdraw(place)
        val isInView = isInView(place)
        // Someone at the computer sees it there. If they leave without dealing with it, it is told then.
        if (!isInView && isPresent && kind != NoticeKind.Done) return
        known[place] = news
        if (isInView || isPresent || (kind == NoticeKind.Done && !paired.state.value.settings.notifiesDone)) return
        shown += place
        sink.show(SessionNotice(place, kind, session.agent, session.title, session.cards.firstOrNull()?.content))
    }

    private fun isInView(place: SessionPlace) = when (val inView = inView) {
        InView.Everything -> true
        InView.Nothing -> false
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
