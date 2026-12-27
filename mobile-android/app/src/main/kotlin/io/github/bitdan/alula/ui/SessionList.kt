package io.github.bitdan.alula.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.sizeIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.selected
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.Session
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.sync.LocalSession
import io.github.bitdan.alula.sync.NewChatStart
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.ProjectGroup
import io.github.bitdan.alula.sync.SessionAction
import io.github.bitdan.alula.sync.actionsFor
import io.github.bitdan.alula.sync.groupSessions
import io.github.bitdan.alula.sync.isActive
import io.github.bitdan.alula.sync.matches
import kotlinx.coroutines.delay

/** What the list looked like before a conversation covered it. */
class SessionListMemory {
    val query = TextFieldState()
    val scroll = LazyListState()

    /** Whether a project is open, by computer and project. */
    val isOpen = mutableStateMapOf<Pair<String, String>, Boolean>()
}

@Composable
fun SessionList(
    selected: PairedComputer,
    memory: SessionListMemory,
    selectedKey: String?,
    showsStatus: Boolean,
    onSelect: (String) -> Unit,
    onAction: (LocalSession, SessionAction) -> Unit,
    onArchive: () -> Unit,
    onTransfer: () -> Unit,
    /** Null when this device may only read. */
    onNewChat: ((NewChatStart) -> Unit)?,
    onSettings: () -> Unit,
    onDiagnose: () -> Unit,
) {
    val sessions by selected.computer.state.watch { it.sessions }
    val isOnline by selected.computer.state.watch { it.status == LinkStatus.Online }
    val access by selected.computer.state.watch { it.access }
    val canSeeArchive by selected.computer.state.watch { it.canSeeArchive }
    val now by produceState(System.currentTimeMillis()) {
        while (true) {
            delay(30_000)
            value = System.currentTimeMillis()
        }
    }
    val query = memory.query.text.toString()
    val groups = remember(sessions, query) { groupSessions(sessions.filter { matches(it.session, query) }) }
    var pullsOf by remember(selected.id) { mutableStateOf<String?>(null) }
    val look = RowLook(now, selectedKey, access, onSelect, onAction) { pullsOf = it }

    Column {
        Header(selected, isOnline, onSettings)
        if (showsStatus) StatusBanner(selected.computer, onDiagnose)
        val updater = LocalUpdater.current
        LazyColumn(Modifier.weight(1f), memory.scroll, PaddingValues(start = 12.dp, end = 12.dp, bottom = 12.dp)) {
            if (updater != null) item(key = "update") { UpdateCard(updater, Modifier.padding(vertical = 6.dp), isBrief = true) }
            if (query.isEmpty()) item(key = "transfer") { TransferLink(selected.computer.transfers, onTransfer) }
            if (groups.waiting.isEmpty() && groups.pinned.isEmpty() && groups.projects.isEmpty() && (query.isNotEmpty() || isOnline)) {
                item(key = "empty") {
                    Text(stringResource(if (query.isEmpty()) R.string.no_sessions else R.string.nothing_found), Modifier.padding(14.dp), color = palette.muted, fontSize = 14.sp)
                }
            }
            if (groups.waiting.isNotEmpty()) {
                item(key = "waiting") { SectionTitle(R.string.waiting_for_you) }
                rows(groups.waiting, look)
            }
            if (groups.pinned.isNotEmpty()) {
                item(key = "pinned") { SectionTitle(R.string.pinned) }
                rows(groups.pinned, look)
            }
            groups.projects.forEachIndexed { index, group ->
                val place = selected.id to group.key
                // Like on the computer: the project in use is open, and searching looks into all of them.
                val isOpen = query.isNotEmpty() || (memory.isOpen[place] ?: (index == 0))
                item(key = "project/${group.key}") { ProjectHeader(group, isOpen, onNewChat) { memory.isOpen[place] = !isOpen } }
                rows(group.sessions.filter { isOpen || it.session.isActive || it.key == selectedKey }, look, isInProject = true)
            }
            if (canSeeArchive) item(key = "archive") { ArchiveLink(onArchive) }
        }
        // At the bottom, where a thumb reaches both.
        Row(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            SearchBox(memory.query, Modifier.weight(1f))
            if (onNewChat != null) SymbolButton(R.drawable.ic_add, stringResource(R.string.new_chat), Modifier.size(48.dp), isFilled = true) { onNewChat(NewChatStart()) }
        }
    }
    pullsOf?.let { key ->
        val openPull = {
            pullsOf = null
            selected.computer.state.value.find(key)?.let { onAction(it, SessionAction.OpenPull) }
            Unit
        }
        ProgressView(selected.computer, key, ProgressPage.Pulls, openPull) { pullsOf = null }
    }
}

/** What the rows of all groups have in common. */
private class RowLook(
    val now: Long,
    val selectedKey: String?,
    val access: Access,
    val onSelect: (String) -> Unit,
    val onAction: (LocalSession, SessionAction) -> Unit,
    val onPulls: (String) -> Unit,
)

@Composable
private fun SectionTitle(@StringRes title: Int) =
    Text(stringResource(title), Modifier.padding(start = 14.dp, top = 10.dp, bottom = 6.dp).semantics { heading() }, color = palette.muted, fontSize = 13.sp)

@Composable
private fun ArchiveLink(onClick: () -> Unit) = Row(
    Modifier.fillMaxWidth().padding(top = 10.dp).clickable(role = Role.Button, onClick = onClick).heightIn(min = 48.dp).padding(horizontal = 6.dp),
    Arrangement.spacedBy(6.dp),
    Alignment.CenterVertically,
) {
    Icon(painterResource(R.drawable.ic_archive), null, Modifier.size(18.dp), palette.muted)
    Text(stringResource(R.string.archived), color = palette.muted, fontSize = 15.sp)
}

@Composable
private fun Header(selected: PairedComputer, isOnline: Boolean, onSettings: () -> Unit) {
    val name by selected.computer.state.watch { it.name }
    Row(Modifier.padding(start = 20.dp, end = 10.dp, top = 10.dp, bottom = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).clickable(onClickLabel = stringResource(R.string.computers), role = Role.Button, onClick = onSettings)) {
            Text(stringResource(R.string.sessions), Modifier.semantics { heading() }, fontSize = 26.sp, lineHeight = 34.sp, fontWeight = FontWeight.Bold)
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                Box(Modifier.size(8.dp).background(if (isOnline) palette.ok else palette.muted, CircleShape))
                Text(name.ifEmpty { selected.addresses.first() }, color = palette.muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        SymbolButton(R.drawable.ic_settings, stringResource(R.string.settings), onClick = onSettings)
    }
}

/** Rows that look like one card, although the list lays them out one by one. */
private fun LazyListScope.rows(sessions: List<LocalSession>, look: RowLook, isInProject: Boolean = false) {
    itemsIndexed(sessions, { _, it -> it.key }) { index, session ->
        Column(Modifier.clip(cardPart(index, sessions.lastIndex)).background(palette.surface)) {
            if (index > 0) HorizontalDivider(Modifier.padding(start = 14.dp), color = palette.border)
            SessionRow(session, look, isInProject)
        }
    }
}

@Composable
private fun ProjectHeader(group: ProjectGroup, isOpen: Boolean, onNewChat: ((NewChatStart) -> Unit)?, onToggle: () -> Unit) {
    Row(
        Modifier.fillMaxWidth().padding(top = 6.dp).clickable(role = Role.Button, onClick = onToggle).heightIn(min = 48.dp).padding(horizontal = 6.dp),
        Arrangement.spacedBy(6.dp),
        Alignment.CenterVertically,
    ) {
        Icon(painterResource(if (isOpen) R.drawable.ic_unfolded else R.drawable.ic_folded), null, Modifier.size(18.dp), palette.muted)
        Row(Modifier.weight(1f), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
            Text(group.name, Modifier.weight(1f, fill = false), fontSize = 16.sp, fontWeight = FontWeight.Bold, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(group.sessions.size.toString(), color = palette.muted, fontSize = 13.sp)
        }
        if (onNewChat != null) {
            SymbolButton(R.drawable.ic_add, stringResource(R.string.new_chat_in, group.name)) {
                val latest = group.sessions.first().session
                onNewChat(NewChatStart(latest.project, group.name, latest.agent))
            }
        }
    }
}

@Composable
private fun SessionRow(local: LocalSession, look: RowLook, isInProject: Boolean) {
    val session = local.session
    val isSelected = local.key == look.selectedKey
    var isMenuOpen by remember { mutableStateOf(false) }
    val stateColor = when (session.state) {
        SessionState.Asking -> palette.warning
        SessionState.Failed -> palette.danger
        SessionState.Running -> palette.accent
        SessionState.Done -> palette.ok
        SessionState.Preparing -> palette.muted
        SessionState.Idle -> if (session.unread && !local.isGone) palette.ok else palette.muted
    }
    // On the computer nothing is left to do something with.
    val openMenu = { isMenuOpen = true }.takeUnless { local.isGone }
    val pulls = session.pulls?.takeUnless { local.isGone }
    Box {
        Column(
            Modifier
                .fillMaxWidth()
                .background(if (isSelected) palette.selected else palette.surface)
                .combinedClickable(onLongClickLabel = stringResource(R.string.session_menu), onLongClick = openMenu) { look.onSelect(local.key) }
                .semantics { selected = isSelected }
                .heightIn(min = 60.dp)
                .padding(horizontal = 14.dp, vertical = 10.dp),
            Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
        ) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(session.title, Modifier.weight(1f), fontSize = 16.sp, lineHeight = 22.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(
                    describe(local, look.now, LocalResources.current),
                    color = stateColor,
                    fontSize = 13.sp,
                    fontWeight = if (session.state == SessionState.Asking) FontWeight.Bold else null,
                )
            }
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
                Row(Modifier.weight(1f), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                    Text(placeOf(session, isInProject), Modifier.weight(1f, fill = false), color = palette.muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    if (session.pinned) Icon(painterResource(R.drawable.ic_pinned), stringResource(R.string.pinned), Modifier.size(14.dp), palette.muted)
                    if (session.fullAuto) Icon(painterResource(R.drawable.ic_full_auto), stringResource(R.string.full_auto), Modifier.size(14.dp), palette.warning)
                    if (session.muted) Icon(painterResource(R.drawable.ic_muted), stringResource(R.string.muted), Modifier.size(14.dp), palette.muted)
                }
                // Only keeps the place: what can be tapped lies over it.
                if (pulls != null) PullBadge(pulls, Modifier.alpha(0f).clearAndSetSemantics {})
            }
            SessionMenu(isMenuOpen, actionsFor(session, look.access, isInView = isSelected), { isMenuOpen = false }) { look.onAction(local, it) }
        }
        if (pulls != null) {
            // Larger than it looks, so that a finger does not open the session instead.
            Box(
                Modifier.align(Alignment.BottomEnd).clickable(role = Role.Button) { look.onPulls(local.key) }.sizeIn(minWidth = 56.dp, minHeight = 44.dp).padding(end = 14.dp, bottom = 10.dp),
                Alignment.BottomEnd,
            ) { PullBadge(pulls) }
        }
    }
}

/** Under its project only a folder inside it is worth a word. */
fun placeOf(session: Session, isInProject: Boolean = false): String {
    val folder = session.folder.takeUnless { isInProject && it == (session.project?.name ?: it) }
    return listOfNotNull(agentName(session.agent), folder, session.branch).filter { it.isNotEmpty() }.joinToString(" · ")
}
