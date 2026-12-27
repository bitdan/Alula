package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.Ability
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.Card
import io.github.bitdan.alula.protocol.Entry
import io.github.bitdan.alula.protocol.EntryKind
import io.github.bitdan.alula.protocol.ForkScope
import io.github.bitdan.alula.protocol.Session
import io.github.bitdan.alula.protocol.SessionState

// What the lists show, and in which order. How it looks is up to the interface.

/** One thing in a conversation. [id] stays the same while it changes. */
public sealed interface Row {
    public val id: String

    /** [isLive]: the agent is still writing it. */
    public data class Said(val entry: Entry, val isLive: Boolean) : Row {
        override val id: String get() = entry.id
    }

    public data class Outgoing(val message: OutgoingMessage) : Row {
        override val id: String get() = "outgoing/${message.id}"
    }

    public data class Asked(val card: Card) : Row {
        override val id: String get() = "card/${card.id}"
    }

    /** The agent is busy. [since] is null when unknown. */
    public data class Working(val since: Long?) : Row {
        override val id: String get() = "working"
    }

    /** The computer still makes the worktree; the agent starts after that. */
    public data object Preparing : Row {
        override val id: String get() = "preparing"
    }
}

/** The conversation, then what this device is still sending, then what waits for the user. */
public fun buildRows(entries: List<Entry>, outgoing: List<OutgoingMessage>, session: Session?): List<Row> = buildList {
    val isWorking = session?.state == SessionState.Running || session?.state == SessionState.Asking
    val last = entries.lastOrNull()
    for (entry in entries) {
        // An empty note only separates. It may still carry what the turn took.
        if (entry.kind == EntryKind.Note && entry.text.isEmpty() && entry.took == null && entry.tokens == null && entry.ended == null) continue
        add(Row.Said(entry, isLive = isWorking && entry === last && entry.kind == EntryKind.Agent && entry.took == null && entry.ended == null))
    }
    // For a moment there may be both.
    val arrived = entries.mapNotNullTo(HashSet()) { it.sent }
    outgoing.filter { it.id !in arrived }.mapTo(this) { Row.Outgoing(it) }
    session?.cards?.mapTo(this) { Row.Asked(it) }
    if (session?.state == SessionState.Running && session.cards.isEmpty()) add(Row.Working(session.since))
    if (session?.state == SessionState.Preparing) add(Row.Preparing)
}

/** The answers of the turn that ends with [id]. Null when its beginning is not here yet: half an answer is worse than none. */
public fun answersOf(entries: List<Entry>, id: String): List<Entry>? {
    val turn = entries.takeWhile { it.id != id } + (entries.find { it.id == id } ?: return null)
    val asked = turn.indexOfLast { it.kind == EntryKind.User }
    if (asked < 0 && turn.first().at > 0) return null
    return turn.drop(asked + 1).filter { it.kind == EntryKind.Agent && it.text.isNotBlank() }
}

/** The answers that a session can be forked after. */
public fun forkable(entries: List<Entry>, scope: ForkScope): Set<String> = when (scope) {
    ForkScope.None -> emptySet()
    ForkScope.Any -> entries.filter { it.ended != null }.mapTo(HashSet()) { it.id }
    ForkScope.Last -> setOfNotNull(entries.lastOrNull { it.ended != null || it.kind == EntryKind.User }?.takeIf { it.ended != null }?.id)
}

/** [key] is the path of the project, or the name of the folder when the computer is too old to say more. */
public data class ProjectGroup(val key: String, val name: String, val sessions: List<LocalSession>)

public data class SessionGroups(val waiting: List<LocalSession>, val pinned: List<LocalSession>, val projects: List<ProjectGroup>)

/**
 * What waits for the user is listed apart and only there, then what is pinned, also only there. The
 * projects used last come first, and so do the sessions in them.
 */
public fun groupSessions(sessions: List<LocalSession>): SessionGroups {
    val (waiting, others) = sessions.sortedByDescending { it.session.touched }
        .partition { it.session.state == SessionState.Asking || it.session.cards.isNotEmpty() }
    val (pinned, usual) = others.partition { it.session.pinned }
    val projects = usual.groupBy { it.session.project?.path ?: it.session.folder }.map { (key, inProject) ->
        val first = inProject.first().session
        ProjectGroup(key, first.project?.name ?: first.folder, inProject)
    }
    return SessionGroups(waiting, pinned, projects)
}

/** Whether every word of [query] is somewhere in what the list says about the session. */
public fun matches(session: Session, query: String): Boolean =
    matches(query, session.title, session.folder, session.project?.name.orEmpty(), session.branch.orEmpty())

/** Whether every word of [query] is somewhere in [texts]. */
public fun matches(query: String, vararg texts: String): Boolean {
    val all = texts.joinToString("\n").lowercase()
    return query.lowercase().split(' ', '\t', '\n', '\u3000').all { it in all }
}

/** Listed even when its project is folded: something happens in it, or the user has not seen what did. */
public val Session.isActive: Boolean get() = state != SessionState.Idle || unread

/** Something to look at: the agent is done, or the user wants to come back to it. */
public val Session.isUnseen: Boolean get() = state == SessionState.Done || unread

/** What the menu of a session offers. [id] is its name in the shared tests. */
public enum class SessionAction(public val id: String) {
    Pin("pin"),
    Unpin("unpin"),
    MarkUnread("mark_unread"),
    MarkSeen("mark_seen"),
    Rename("rename"),
    Fork("fork"),
    OpenPull("open_pull"),
    Mute("mute"),
    Unmute("unmute"),
    Archive("archive"),
    RemoveTree("remove_tree"),
    Delete("delete"),
}

/** In the order of the menu. [isInView]: marked unread, it would be seen again at once. */
public fun actionsFor(session: Session, access: Access, isInView: Boolean = false): List<SessionAction> = buildList {
    val mayChange = access != Access.Read
    fun can(ability: Ability) = mayChange && ability in session.abilities
    if (can(Ability.Pin)) add(if (session.pinned) SessionAction.Unpin else SessionAction.Pin)
    if (can(Ability.Unread)) {
        if (session.isUnseen) add(SessionAction.MarkSeen) else if (!isInView) add(SessionAction.MarkUnread)
    }
    if (can(Ability.Rename)) add(SessionAction.Rename)
    if (can(Ability.ForkAll)) add(SessionAction.Fork)
    if (can(Ability.OpenPull)) add(SessionAction.OpenPull)
    // Only for this device, which may always do that.
    add(if (session.muted) SessionAction.Unmute else SessionAction.Mute)
    if (can(Ability.Archive)) add(SessionAction.Archive)
    if (can(Ability.RemoveTree)) add(SessionAction.RemoveTree)
    if (can(Ability.Delete)) add(SessionAction.Delete)
}

/**
 * Null when the computer does not say, or says something that contradicts `fullAuto`: it also reports
 * full auto when it is not sure, and that must not be hidden behind a harmless name.
 */
public val Session.modeName: String? get() = modes.find { it.id == mode }?.takeIf { it.fullAuto == fullAuto }?.name

public sealed interface Ago {
    public data object Unknown : Ago

    public data object Now : Ago

    public data class Minutes(val count: Long) : Ago

    public data class Hours(val count: Long) : Ago

    public data class Days(val count: Long) : Ago

    /** Longer than a week: better shown as a date. */
    public data object Earlier : Ago
}

/** Both in Unix milliseconds; 0 is the computer's way to say that nothing happened yet. */
public fun timeAgo(time: Long, now: Long): Ago {
    if (time <= 0) return Ago.Unknown
    val minutes = (now - time) / 60_000
    return when {
        minutes < 1 -> Ago.Now
        minutes < 60 -> Ago.Minutes(minutes)
        minutes < 24 * 60 -> Ago.Hours(minutes / 60)
        minutes < 7 * 24 * 60 -> Ago.Days(minutes / (24 * 60))
        else -> Ago.Earlier
    }
}

/** Such as `18.2k`. */
public fun formatCount(count: Long): String = when {
    count < 1000 -> count.toString()
    // 999 950 and more would round to 1000.0k.
    count < 999_950 -> tenths(count, 1000) + "k"
    else -> tenths(count, 1_000_000) + "M"
}

private fun tenths(count: Long, unit: Long): String {
    val rounded = (count * 10 + unit / 2) / unit
    return "${rounded / 10}.${rounded % 10}"
}

/** Long text in pieces a list can show one by one; in one piece it would freeze the screen. */
public fun splitIntoChunks(text: String, size: Int = 3000): List<String> = buildList {
    var start = 0
    while (start < text.length) {
        val newline = text.indexOf('\n', minOf(start + size, text.length))
        val end = when {
            text.length - start <= size -> text.length
            newline in 0..start + 2 * size -> newline
            text[start + size].isLowSurrogate() -> start + size + 1
            else -> start + size
        }
        add(text.substring(start, end))
        start = if (end < text.length && text[end] == '\n') end + 1 else end
    }
}
