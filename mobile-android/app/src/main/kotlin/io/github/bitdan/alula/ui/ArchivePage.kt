package io.github.bitdan.alula.ui

import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.material3.DropdownMenu
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.Ability
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.Archive
import io.github.bitdan.alula.protocol.ArchivedSession
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.matches
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter

internal fun archiveTime(time: Long, now: Long, zone: ZoneId = ZoneId.systemDefault()): String {
    if (time <= 0) return ""
    val at = Instant.ofEpochMilli(time).atZone(zone)
    val today = Instant.ofEpochMilli(now).atZone(zone).toLocalDate()
    val pattern = when {
        at.toLocalDate() == today -> "HH:mm"
        at.year == today.year -> "MM-dd HH:mm"
        else -> "yyyy-MM-dd HH:mm"
    }
    return at.format(DateTimeFormatter.ofPattern(pattern))
}

internal fun ArchivedSession.inProject(key: String?): Boolean = key == null || (project?.path ?: folder) == key

/** What was archived on the computer, used last first. */
@Composable
fun ArchivePage(computer: Computer, actions: SessionActions, projectKey: String?, memory: ChatListMemory, onBack: () -> Unit) {
    val logic = LocalLogic.current
    val isOnline by computer.state.watch { it.status == LinkStatus.Online }
    val mayChange by computer.state.watch { it.access != Access.Read }
    val now = rememberNow()
    val query = memory.query.text.toString()
    var tries by remember { mutableIntStateOf(0) }
    var archive by remember { mutableStateOf<Archive?>(null) }
    var failure by remember { mutableStateOf<Int?>(null) }
    LaunchedEffect(isOnline, actions.archiveChanges, tries) {
        when (val answer = logic.ask<Answer<Archive>>(computer::getArchive)) {
            is Answer.Got -> {
                archive = answer.value
                failure = null
            }
            is Answer.Failed -> failure = describe(answer.result)
        }
    }

    var preview by remember(computer, projectKey) { mutableStateOf<ArchivedSession?>(null) }
    preview?.let {
        ArchivePreviewPage(computer, it) { preview = null }
        return
    }
    val known = archive
    val scoped = known?.sessions.orEmpty().filter { it.inProject(projectKey) }
    val found = scoped.filter { matches(query, it.title, it.folder, it.project?.name.orEmpty(), it.branch.orEmpty(), it.summary.orEmpty()) }
    val hint = when {
        failure != null -> failure
        known == null -> R.string.loading_short
        scoped.isEmpty() -> R.string.no_archived
        found.isEmpty() -> R.string.nothing_found
        else -> null
    }
    Column {
        SearchHeader(memory, stringResource(R.string.archived), onBack, canFilter = false)
        LazyColumn(Modifier.weight(1f), memory.scroll, ListPadding) {
            if (hint != null) item(key = "hint") { Hint(stringResource(hint), Modifier.padding(vertical = 8.dp)) }
            if (failure != null && isOnline) item(key = "retry") { SideButton(stringResource(R.string.retry), Modifier.padding(bottom = 8.dp)) { tries += 1 } }
            items(found, { it.record }) { session ->
                ArchivedRow(session, now, mayChange && isOnline, actions) { preview = session }
            }
            if (known?.more == true) item(key = "more") { Hint(stringResource(R.string.more_archived), Modifier.padding(vertical = 12.dp)) }
        }
    }
}

@Composable
private fun ArchivedRow(session: ArchivedSession, now: Long, canChange: Boolean, actions: SessionActions, onPreview: () -> Unit) {
    var isMenuOpen by remember { mutableStateOf(false) }
    val close = { isMenuOpen = false }
    val details = listOfNotNull(agentName(session.agent), session.project?.name ?: session.folder, session.branch).joinToString(" · ")
    Box {
        ChatRow(
            session.title,
            archiveTime(session.touched, now),
            session.summary ?: details,
            { AgentAvatar(session.agent) },
            Modifier.clip(RowShape).combinedClickable(
                enabled = session.preview || canChange,
                role = if (session.preview) Role.Button else Role.DropdownList,
                onLongClickLabel = stringResource(R.string.session_menu),
                onLongClick = if (canChange) ({ isMenuOpen = true }) else null,
                onClick = { if (session.preview) onPreview() else isMenuOpen = true },
            ),
            details = details.takeIf { session.summary != null },
        )
        DropdownMenu(isMenuOpen && canChange, close, containerColor = palette.surface) {
            MenuItem(R.string.unarchive_and_open, onClose = close) { actions.restore(session, opens = true) }
            MenuItem(R.string.unarchive, onClose = close) { actions.restore(session, opens = false) }
            if (Ability.Delete in session.abilities) MenuItem(R.string.delete_session, isDangerous = true, onClose = close) { actions.askToDelete(session) }
        }
    }
}
