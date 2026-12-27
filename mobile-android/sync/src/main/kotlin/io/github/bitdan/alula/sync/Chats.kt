package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.Session
import io.github.bitdan.alula.protocol.SessionState

// What the list of chats and the overview show, from what the sessions say. Nothing of it is kept.

/** [key] is the path of the project, or the name of the folder when the computer is too old to say more. */
public data class ProjectGroup(val key: String, val name: String, val sessions: List<LocalSession>) {
    /** How many wait for the user. */
    val asking: Int = sessions.count { it.session.needsUser }

    /** The one that matters most now: its line stands for the project. */
    val top: LocalSession = sessions.minBy { urgencyOf(it.session) }

    val at: Long = sessions.maxOf { it.session.placedAt }
}

public data class SessionGroups(val pinned: List<LocalSession>, val projects: List<ProjectGroup>)

/** What is pinned is listed apart and only there. The projects used last come first, and so do the sessions in them. */
public fun groupSessions(sessions: List<LocalSession>): SessionGroups {
    val (pinned, others) = latestFirst(sessions).partition { it.session.pinned }
    val projects = others.groupBy { it.session.project?.path ?: it.session.folder }.map { (key, inProject) ->
        val first = inProject.first().session
        ProjectGroup(key, first.project?.name ?: first.folder, inProject)
    }
    return SessionGroups(pinned, projects)
}

/** The number of [waiting] is what the badge says. */
public data class Overview(val waiting: List<LocalSession>, val running: List<LocalSession>, val finished: List<LocalSession>)

public fun overviewOf(sessions: List<LocalSession>): Overview {
    // On the computer nothing is left to do something with.
    val (waiting, others) = latestFirst(sessions.filterNot { it.isGone }).partition { it.session.needsUser }
    val (running, rest) = others.partition { it.session.state == SessionState.Running || it.session.state == SessionState.Preparing }
    return Overview(waiting, running, rest.filter { it.session.state == SessionState.Failed || it.session.isUnseen })
}

public val Session.needsUser: Boolean get() = state == SessionState.Asking || cards.isNotEmpty()

/** While it answers, a session stays where it was when it began, or the list would never be still. */
public val Session.placedAt: Long get() = since.takeIf { state == SessionState.Running } ?: touched

/** One line about a session for lists. Every text is from the conversation, and only ever text. */
public sealed interface Progress {
    /** It waits for an answer to this. */
    public data class Asking(val text: String) : Progress

    public data class Step(val step: Long, val steps: Long, val text: String) : Progress

    /** How the last answer or error begins. */
    public data class Said(val text: String) : Progress

    /** There is only the state to tell. */
    public data object State : Progress
}

public fun progressOf(session: Session): Progress {
    val brief = session.brief ?: return Progress.State
    val (step, steps) = brief.step to brief.steps
    return when (session.state) {
        SessionState.Asking -> Progress.Asking(brief.text)
        SessionState.Running -> if (step != null && steps != null) Progress.Step(step, steps, brief.text) else Progress.State
        SessionState.Preparing -> Progress.State
        SessionState.Done, SessionState.Failed, SessionState.Idle -> Progress.Said(brief.text)
    }
}

private fun latestFirst(sessions: List<LocalSession>) = sessions.sortedByDescending { it.session.placedAt }

private fun urgencyOf(session: Session): Int = when {
    session.needsUser -> 0
    session.state == SessionState.Failed -> 1
    session.state == SessionState.Preparing -> 2
    session.state == SessionState.Running -> 3
    session.isUnseen -> 4
    else -> 5
}
