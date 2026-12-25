package io.github.bitdan.alula.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.RectangleShape
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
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
import io.github.bitdan.alula.protocol.Session
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.sync.LocalSession
import io.github.bitdan.alula.sync.NewChatStart
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.ProjectGroup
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
    /** Null when this device may only read. */
    onNewChat: ((NewChatStart) -> Unit)?,
    onSettings: () -> Unit,
    onDiagnose: () -> Unit,
) {
    val sessions by selected.computer.state.watch { it.sessions }
    val isOnline by selected.computer.state.watch { it.status == LinkStatus.Online }
    val now by produceState(System.currentTimeMillis()) {
        while (true) {
            delay(30_000)
            value = System.currentTimeMillis()
        }
    }
    val query = memory.query.text.toString()
    val groups = remember(sessions, query) { groupSessions(sessions.filter { matches(it.session, query) }) }
    val waitingTitle = stringResource(R.string.waiting_for_you)

    Column {
        Header(selected, isOnline, onSettings)
        if (showsStatus) StatusBanner(selected.computer, onDiagnose)
        val updater = LocalUpdater.current
        LazyColumn(Modifier.weight(1f), memory.scroll, PaddingValues(start = 12.dp, end = 12.dp, bottom = 12.dp)) {
            if (updater != null) item(key = "update") { UpdateCard(updater, Modifier.padding(vertical = 6.dp), isBrief = true) }
            if (groups.waiting.isEmpty() && groups.projects.isEmpty() && (query.isNotEmpty() || isOnline)) {
                item(key = "empty") {
                    Text(stringResource(if (query.isEmpty()) R.string.no_sessions else R.string.nothing_found), Modifier.padding(14.dp), color = palette.muted, fontSize = 14.sp)
                }
            }
            if (groups.waiting.isNotEmpty()) {
                item(key = "waiting") {
                    Text(waitingTitle, Modifier.padding(start = 14.dp, top = 10.dp, bottom = 6.dp).semantics { heading() }, color = palette.muted, fontSize = 13.sp)
                }
                rows(groups.waiting, now, selectedKey, isInProject = false, onSelect)
            }
            groups.projects.forEachIndexed { index, group ->
                val place = selected.id to group.key
                // Like on the computer: the project in use is open, and searching looks into all of them.
                val isOpen = query.isNotEmpty() || (memory.isOpen[place] ?: (index == 0))
                item(key = "project/${group.key}") { ProjectHeader(group, isOpen, onNewChat) { memory.isOpen[place] = !isOpen } }
                rows(group.sessions.filter { isOpen || it.session.isActive || it.key == selectedKey }, now, selectedKey, isInProject = true, onSelect)
            }
        }
        // At the bottom, where a thumb reaches both.
        Row(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            SearchBox(memory.query, Modifier.weight(1f))
            if (onNewChat != null) SymbolButton(R.drawable.ic_add, stringResource(R.string.new_chat), Modifier.size(48.dp), isFilled = true) { onNewChat(NewChatStart()) }
        }
    }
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
private fun LazyListScope.rows(sessions: List<LocalSession>, now: Long, selectedKey: String?, isInProject: Boolean, onSelect: (String) -> Unit) {
    itemsIndexed(sessions, { _, it -> it.key }) { index, session ->
        val top = if (index == 0) 14.dp else 0.dp
        val bottom = if (index == sessions.lastIndex) 14.dp else 0.dp
        val shape = if (top == bottom && top == 0.dp) RectangleShape else RoundedCornerShape(top, top, bottom, bottom)
        Column(Modifier.clip(shape).background(palette.surface)) {
            if (index > 0) HorizontalDivider(Modifier.padding(start = 14.dp), color = palette.border)
            SessionRow(session, now, isInProject, session.key == selectedKey) { onSelect(session.key) }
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
private fun SessionRow(local: LocalSession, now: Long, isInProject: Boolean, isSelected: Boolean, onClick: () -> Unit) {
    val session = local.session
    val stateColor = when (session.state) {
        SessionState.Asking -> palette.warning
        SessionState.Failed -> palette.danger
        SessionState.Running -> palette.accent
        SessionState.Done -> palette.ok
        SessionState.Preparing, SessionState.Idle -> palette.muted
    }
    Column(
        Modifier
            .fillMaxWidth()
            .background(if (isSelected) palette.selected else palette.surface)
            .clickable(onClick = onClick)
            .semantics { selected = isSelected }
            .heightIn(min = 60.dp)
            .padding(horizontal = 14.dp, vertical = 10.dp),
        Arrangement.spacedBy(3.dp, Alignment.CenterVertically),
    ) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(session.title, Modifier.weight(1f), fontSize = 16.sp, lineHeight = 22.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(
                describe(local, now, LocalResources.current),
                color = stateColor,
                fontSize = 13.sp,
                fontWeight = if (session.state == SessionState.Asking) FontWeight.Bold else null,
            )
        }
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(placeOf(session, isInProject), Modifier.weight(1f, fill = false), color = palette.muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (session.fullAuto) Icon(painterResource(R.drawable.ic_full_auto), stringResource(R.string.full_auto), Modifier.size(14.dp), palette.warning)
            if (session.muted) Icon(painterResource(R.drawable.ic_muted), stringResource(R.string.muted), Modifier.size(14.dp), palette.muted)
        }
    }
}

/** Under its project only a folder inside it is worth a word. */
fun placeOf(session: Session, isInProject: Boolean = false): String {
    val folder = session.folder.takeUnless { isInProject && it == (session.project?.name ?: it) }
    return listOfNotNull(agentName(session.agent), folder, session.branch).filter { it.isNotEmpty() }.joinToString(" · ")
}
