package io.github.bitdan.alula.ui

import android.content.Context
import android.content.res.Resources
import androidx.activity.compose.BackHandler
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListScope
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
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
import androidx.core.content.edit
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.Session
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.protocol.TransferContent
import io.github.bitdan.alula.protocol.TransferState
import io.github.bitdan.alula.sync.ComputerState
import io.github.bitdan.alula.sync.LocalSession
import io.github.bitdan.alula.sync.NewChatStart
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.PairedState
import io.github.bitdan.alula.sync.Progress
import io.github.bitdan.alula.sync.ProjectGroup
import io.github.bitdan.alula.sync.SessionAction
import io.github.bitdan.alula.sync.actionsFor
import io.github.bitdan.alula.sync.groupSessions
import io.github.bitdan.alula.sync.isUnseen
import io.github.bitdan.alula.sync.matches
import io.github.bitdan.alula.sync.needsUser
import io.github.bitdan.alula.sync.placedAt
import io.github.bitdan.alula.sync.progressOf
import io.github.bitdan.alula.sync.safeFileName
import kotlinx.coroutines.delay

// Projects and computers, the ones used last first. A project leads to its sessions.

internal enum class ChatFilter(@param:StringRes val label: Int) {
    All(R.string.all_chats), Unread(R.string.unread), Waiting(R.string.waiting_for_you), Running(R.string.overview_running), Trees(R.string.worktree_chats);

    fun accepts(session: Session): Boolean = when (this) {
        All -> true
        Unread -> session.isUnseen
        Waiting -> session.needsUser
        Running -> session.state == SessionState.Running || session.state == SessionState.Preparing
        Trees -> session.branch != null
    }
}

@Composable
private fun FilterMenu(filter: ChatFilter, onChoose: (ChatFilter) -> Unit) {
    var expanded by remember { mutableStateOf(false) }
    Box {
        SymbolButton(R.drawable.ic_filter, stringResource(R.string.chat_filter), isFilled = filter != ChatFilter.All) { expanded = true }
        DropdownMenu(expanded, { expanded = false }, containerColor = palette.surface) {
            for (entry in ChatFilter.entries) MenuItem(entry.label, enabled = entry != filter, onClose = { expanded = false }) { onChoose(entry) }
        }
    }
}

/** What the list looked like before a conversation covered it. */
class ChatListMemory {
    internal var filter by mutableStateOf(ChatFilter.All)
    val query = TextFieldState()
    var isSearching by mutableStateOf(false)
    private val list = LazyListState()
    private var results = LazyListState()
    val scroll get() = if (isSearching) results else list

    fun endSearch() {
        isSearching = false
        filter = ChatFilter.All
        query.clearText()
        results = LazyListState()
    }
}

@Composable
internal fun SearchHeader(
    memory: ChatListMemory,
    title: String,
    onBack: (() -> Unit)? = null,
    canFilter: Boolean = true,
    buttons: @Composable RowScope.() -> Unit = {},
) {
    val back = if (memory.isSearching) memory::endSearch else onBack
    BackHandler(enabled = back != null) { back?.invoke() }
    ListHeader(if (memory.filter == ChatFilter.All) title else stringResource(memory.filter.label), onBack = back) {
        if (memory.isSearching) {
            if (canFilter) FilterMenu(memory.filter) { memory.filter = it }
        } else {
            SymbolButton(R.drawable.ic_search, stringResource(R.string.search)) { memory.isSearching = true }
            buttons()
        }
    }
    if (memory.isSearching) {
        val focus = remember { FocusRequester() }
        LaunchedEffect(memory) { if (memory.query.text.isEmpty() && memory.filter == ChatFilter.All) focus.requestFocus() }
        SearchBox(memory.query, Modifier.padding(start = 12.dp, end = 12.dp, bottom = 8.dp).focusRequester(focus))
    }
}

/** One project of one computer. */
data class ProjectPlace(val computer: String, val key: String)

/** What a tap leads to, and which chat is open next to the list. */
class ChatWays(
    val selectedComputer: String?,
    /** Null while the chat with the computer itself is open. */
    val selectedSession: String?,
    val onSession: (PairedComputer, String) -> Unit,
    val onComputer: (PairedComputer) -> Unit,
    val onProject: (ProjectPlace?) -> Unit,
    val onAction: (PairedComputer, LocalSession, SessionAction) -> Unit,
    val onArchive: (PairedComputer) -> Unit,
    /** Null asks what kind of chat. */
    val onNew: (PairedComputer, NewChatStart?) -> Unit,
    val onDiagnose: (PairedComputer) -> Unit,
)

private sealed interface ChatEntry {
    val at: Long
    val id: String

    class Project(val paired: PairedComputer, val group: ProjectGroup) : ChatEntry {
        override val at get() = group.at
        override val id get() = "project/${paired.id}/${group.key}"
    }

    class Computer(val paired: PairedComputer, override val at: Long) : ChatEntry {
        override val id get() = "computer/${paired.id}"
    }
}

@Composable
fun rememberNow(): Long {
    val now by produceState(System.currentTimeMillis()) {
        while (true) {
            delay(30_000)
            value = System.currentTimeMillis()
        }
    }
    return now
}

@Composable
fun nameOf(paired: PairedComputer): String {
    val name by paired.computer.state.watch { it.name.ifEmpty { paired.addresses.first() } }
    return name
}

/** [select] from every computer, in their order. */
@Composable
fun <T> fromEach(computers: List<PairedComputer>, select: (ComputerState) -> T): List<Pair<PairedComputer, T>> where T : Any =
    computers.map { paired ->
        key(paired.id) {
            val value by paired.computer.state.watch(select = select)
            paired to value
        }
    }

@Composable
fun ChatList(state: PairedState, selected: PairedComputer, memory: ChatListMemory, project: ProjectPlace?, showsStatus: Boolean, ways: ChatWays) {
    val now = rememberNow()
    val several = state.computers.size > 1
    val prefs = LocalContext.current.getSharedPreferences("chat_list", Context.MODE_PRIVATE)
    var archiveAtBottom by remember { mutableStateOf(prefs.getBoolean("archive_at_bottom", false)) }
    val moveArchive = {
        archiveAtBottom = !archiveAtBottom
        // Do not let LazyColumn follow the moved row to the bottom.
        memory.scroll.requestScrollToItem(0)
        prefs.edit { putBoolean("archive_at_bottom", archiveAtBottom) }
    }
    fun LazyListScope.archives(bottom: Boolean, computers: List<PairedComputer>) {
        if (!memory.isSearching && bottom == archiveAtBottom) {
            for (paired in computers) archive(paired, computers.size > 1, ways, bottom, moveArchive)
        }
    }
    val sessions = fromEach(state.computers) { it.sessions }
    val inProject = project?.let { place -> state.computers.find { it.id == place.computer } }
    val group = inProject?.let { paired -> sessions.find { it.first == paired }?.second?.let(::groupSessions)?.projects?.find { it.key == project.key } }
    var pullsOf by remember { mutableStateOf<Pair<PairedComputer, String>?>(null) }
    val filter = memory.filter
    val query = memory.query.text.toString()
    val accepts = { session: Session -> filter.accepts(session) && (query.isEmpty() || matches(session, query)) }
    val row = @Composable { paired: PairedComputer, local: LocalSession, isInProject: Boolean ->
        SessionRow(paired, local, now, isInProject, several, ways) { pullsOf = paired to local.key }
    }
    Column {
        // The last session of a project may leave while its page is open.
        if (inProject != null) {
            SearchHeader(memory, group?.name ?: project.key.substringAfterLast('\\').substringAfterLast('/'), { ways.onProject(null) }) {
                val latest = group?.sessions?.firstOrNull()?.session
                val canStart by inProject.computer.state.watch { it.access != Access.Read }
                if (canStart && latest != null) {
                    SymbolButton(R.drawable.ic_add, stringResource(R.string.new_chat_in, group.name)) { ways.onNew(inProject, NewChatStart(latest.project)) }
                }
            }
            if (showsStatus) StatusBanner(inProject.computer) { ways.onDiagnose(inProject) }
            LazyColumn(Modifier.weight(1f), memory.scroll, ListPadding) {
                archives(false, listOf(inProject))
                val visible = group?.sessions.orEmpty().filter { accepts(it.session) }
                if (group != null && visible.isEmpty()) item { Hint(stringResource(R.string.nothing_found)) }
                items(visible, { it.key }) { row(inProject, it, true) }
                if (group == null) item(key = "empty") { Hint(stringResource(R.string.project_empty), Modifier.padding(vertical = 14.dp)) }
                archives(true, listOf(inProject))
            }
            return@Column
        }
        SearchHeader(memory, stringResource(R.string.chats)) {
            SymbolButton(R.drawable.ic_add, stringResource(R.string.new_chat)) { ways.onNew(selected, null) }
        }
        val statuses = fromEach(state.computers) { it.status }
        // With one of several there, it is enough that the others say so in their row.
        if (showsStatus && statuses.none { it.second == LinkStatus.Online }) StatusBanner(selected.computer) { ways.onDiagnose(selected) }
        val lastSent = state.computers.map { paired ->
            key(paired.id) {
                val at by paired.computer.transfers.state.watch { it.records.lastOrNull()?.item?.at ?: 0 }
                paired to at
            }
        }
        val updater = LocalUpdater.current
        LazyColumn(Modifier.weight(1f), memory.scroll, ListPadding) {
            if (updater != null) item(key = "update") { UpdateCard(updater, Modifier.padding(horizontal = 6.dp, vertical = 6.dp), isBrief = true) }
            if (filter != ChatFilter.All || query.isNotEmpty()) {
                val computers = state.computers.filter { filter == ChatFilter.All && matches(query, it.computer.state.value.name) }
                val found = sessions.flatMap { (paired, all) -> all.filter { accepts(it.session) }.map { paired to it } }.sortedByDescending { it.second.session.placedAt }
                items(computers, { "computer/${it.id}" }) { ComputerRow(it, state, now, ways) }
                items(found, { "${it.first.id}/${it.second.key}" }) { (paired, local) -> row(paired, local, false) }
                if (computers.isEmpty() && found.isEmpty()) item(key = "empty") { Hint(stringResource(R.string.nothing_found), Modifier.padding(vertical = 14.dp)) }
                return@LazyColumn
            }
            archives(false, state.computers)
            val groups = sessions.map { (paired, all) -> paired to groupSessions(all) }
            val pinned = groups.flatMap { (paired, all) -> all.pinned.map { paired to it } }.sortedByDescending { it.second.session.placedAt }
            if (pinned.isNotEmpty()) {
                item(key = "pinned") { ListTitle(R.string.pinned) }
                items(pinned, { "${it.first.id}/${it.second.key}" }) { (paired, local) -> row(paired, local, false) }
            }
            val projects = groups.flatMap { (paired, all) -> all.projects.map { ChatEntry.Project(paired, it) } }
            val computers = lastSent.map { (paired, at) -> ChatEntry.Computer(paired, at) }
            item(key = "devices") { ListTitle(R.string.sched_devices) }
            items(computers.sortedByDescending { it.at }, { it.id }) { ComputerRow(it.paired, state, now, ways) }
            items(state.computers, { "schedule/" + it.id }) { ScheduleEntry(it, ways, several) }
            item(key = "projects") {
                androidx.compose.material3.HorizontalDivider(Modifier.padding(horizontal = 12.dp, vertical = 6.dp), color = palette.border)
                ListTitle(R.string.sched_projects)
            }
            items(projects.sortedByDescending { it.at }, { it.id }) { entry ->
                ProjectRow(entry.paired, entry.group, now, several) { ways.onProject(ProjectPlace(entry.paired.id, entry.group.key)) }
            }
            if (projects.isEmpty() && pinned.isEmpty()) item(key = "empty") { Hint(stringResource(R.string.no_chats), Modifier.padding(vertical = 14.dp)) }
            archives(true, state.computers)
        }
    }
    pullsOf?.let { (paired, key) ->
        val openPull = {
            pullsOf = null
            paired.computer.state.value.find(key)?.let { ways.onAction(paired, it, SessionAction.OpenPull) }
            Unit
        }
        ProgressView(paired.computer, key, ProgressPage.Pulls, openPull) { pullsOf = null }
    }
}

internal val ListPadding = PaddingValues(start = 6.dp, end = 6.dp, bottom = 12.dp)

/** Above a list that fills the page. */
@Composable
fun ListHeader(title: String, onBack: (() -> Unit)? = null, buttons: @Composable RowScope.() -> Unit = {}) {
    Row(Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(start = if (onBack == null) 18.dp else 6.dp, end = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        if (onBack != null) SymbolButton(R.drawable.ic_back, stringResource(R.string.back), onClick = onBack)
        Text(title, Modifier.weight(1f).semantics { heading() }, fontSize = 20.sp, lineHeight = 28.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
        buttons()
    }
}

@Composable
fun ListTitle(@StringRes title: Int) =
    Text(stringResource(title), Modifier.padding(start = 12.dp, top = 10.dp, bottom = 4.dp).semantics { heading() }, color = palette.muted, fontSize = 13.sp)

private fun LazyListScope.archive(paired: PairedComputer, several: Boolean, ways: ChatWays, bottom: Boolean, move: () -> Unit) = item(key = "archive/${paired.id}") {
    val canSee by paired.computer.state.watch { it.canSeeArchive }
    if (!canSee) return@item
    var menu by remember { mutableStateOf(false) }
    val label = if (bottom) R.string.archive_to_top else R.string.archive_to_bottom
    Box {
        Row(
            Modifier.fillMaxWidth().clip(RowShape).combinedClickable(
                role = Role.Button,
                onLongClickLabel = stringResource(label),
                onLongClick = { menu = true },
                onClick = { ways.onArchive(paired) },
            ).heightIn(min = 48.dp).padding(horizontal = 12.dp),
            Arrangement.spacedBy(8.dp),
            Alignment.CenterVertically,
        ) {
            Icon(painterResource(R.drawable.ic_archive), null, Modifier.size(18.dp), palette.muted)
            val title = stringResource(R.string.archived)
            Text(if (several) "$title · ${nameOf(paired)}" else title, color = palette.muted, fontSize = 15.sp)
        }
        DropdownMenu(menu, { menu = false }, containerColor = palette.surface) {
            MenuItem(label, onClose = { menu = false }) { move() }
        }
    }
}

internal val RowShape = RoundedCornerShape(12.dp)

/** The white letter in it is large enough to be read on each of these. */
private val ProjectColor = Color(0xff4a6078)
private val ComputerColor = Color(0xff5b6fc7)

/** A letter on a color. [dot] says how it is, for those who see it; the words next to it say it as well. */
@Composable
fun Avatar(name: String, color: Color, isRound: Boolean = true, dot: Color? = null) {
    Box(Modifier.size(42.dp).clearAndSetSemantics {}) {
        val shape = RoundedCornerShape(if (isRound) 21.dp else 11.dp)
        Box(Modifier.size(40.dp).background(color, shape), Alignment.Center) {
            Text(name.trim().take(1).uppercase(), color = Color.White, fontSize = 17.sp, fontWeight = FontWeight.SemiBold)
        }
        if (dot != null) {
            Box(Modifier.align(Alignment.BottomEnd).size(14.dp).background(palette.grouped, RoundedCornerShape(7.dp)).padding(2.dp).background(dot, RoundedCornerShape(5.dp)))
        }
    }
}

@Composable
fun AgentAvatar(session: Session, isGone: Boolean = false) {
    AgentAvatar(session.agent, colorOf(session).takeUnless { isGone || (session.state == SessionState.Idle && !session.unread) })
}

@Composable
internal fun AgentAvatar(agent: String, dot: Color? = null) {
    val color = when (agent) {
        "claude" -> Color(0xffc2683f)
        "codex" -> Color(0xff3f7d5c)
        "antigravity" -> Color(0xff4d7fa8)
        else -> ProjectColor
    }
    val letter = if (agent == "codex") "X" else agentName(agent)
    Avatar(letter, color, dot = dot)
}

@Composable
fun ComputerAvatar(paired: PairedComputer) {
    val isOnline by paired.computer.state.watch { it.status == LinkStatus.Online }
    Avatar(nameOf(paired), ComputerColor, dot = palette.ok.takeIf { isOnline })
}

@Composable
private fun colorOf(session: Session): Color = when {
    session.needsUser -> palette.warning
    session.state == SessionState.Failed -> palette.danger
    session.state == SessionState.Running -> palette.accent
    session.isUnseen -> palette.ok
    else -> palette.muted
}

@Composable
fun Badge(count: Int, color: Color) {
    if (count > 0) {
        Text(
            if (count > 99) "99+" else count.toString(),
            Modifier.background(color, RoundedCornerShape(9.dp)).padding(horizontal = 6.dp),
            color = palette.background,
            fontSize = 12.sp,
            lineHeight = 18.sp,
            fontWeight = FontWeight.Bold,
        )
    }
}

/** An avatar and two lines, for whatever a chat may be with. */
@Composable
fun ChatRow(
    title: String,
    time: String,
    line: String,
    avatar: @Composable () -> Unit,
    modifier: Modifier = Modifier,
    lineColor: Color = palette.muted,
    isStrong: Boolean = false,
    details: String? = null,
    ends: @Composable RowScope.() -> Unit = {},
) = Row(modifier.fillMaxWidth().heightIn(min = 64.dp).padding(horizontal = 10.dp, vertical = 9.dp), Arrangement.spacedBy(11.dp), Alignment.CenterVertically) {
    avatar()
    Column(Modifier.weight(1f), Arrangement.spacedBy(2.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(title, Modifier.weight(1f), fontSize = 16.sp, lineHeight = 22.sp, fontWeight = if (isStrong) FontWeight.Bold else FontWeight.Medium, maxLines = 1, overflow = TextOverflow.Ellipsis)
            if (time.isNotEmpty()) Text(time, color = palette.muted, fontSize = 12.sp)
        }
        Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
            Text(line, Modifier.weight(1f), color = lineColor, fontSize = 14.sp, lineHeight = 20.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            ends()
        }
        if (details != null) Text(details, color = palette.muted, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
}

@Composable
private fun ProjectRow(paired: PairedComputer, group: ProjectGroup, now: Long, showsComputer: Boolean, onClick: () -> Unit) {
    val resources = LocalResources.current
    val top = group.top
    val said = listOfNotNull(top.session.branch, lineOf(top, resources).ifEmpty { null }).joinToString(" · ")
    val line = if (said.isEmpty()) top.session.title else resources.getString(R.string.line_in, top.session.title, said)
    val title = if (showsComputer) "${group.name} · ${nameOf(paired)}" else group.name
    ChatRow(
        title,
        agoText(group.at, now, resources),
        line,
        { Avatar(group.name, ProjectColor, isRound = false) },
        Modifier.clip(RowShape).clickable(role = Role.Button, onClick = onClick),
        if (group.asking > 0) palette.warning else palette.muted,
    ) {
        if (group.asking > 0) {
            val label = stringResource(R.string.session_asking, group.asking)
            Box(Modifier.clearAndSetSemantics { contentDescription = label }) { Badge(group.asking, palette.warning) }
        }
        Icon(painterResource(R.drawable.ic_folded), null, Modifier.size(16.dp), palette.muted)
    }
}

@Composable
private fun ComputerRow(paired: PairedComputer, state: PairedState, now: Long, ways: ChatWays) {
    val resources = LocalResources.current
    val name = nameOf(paired)
    val isOnline by paired.computer.state.watch { it.status == LinkStatus.Online }
    val latest by paired.computer.transfers.state.watch { it.records.lastOrNull() }
    val unseen by paired.computer.transfers.state.watch(state.seenReceived) { all -> all.received.count { it.receivedOrder > (state.seenReceived[paired.id] ?: 0) } }
    val said = latest?.let { record ->
        val what = when (val content = record.item.content) {
            is TransferContent.Text -> content.text.trim().lineSequence().first()
            is TransferContent.File -> safeFileName(content.name)
            TransferContent.Unknown -> ""
        }
        val isOver = record.state == TransferState.Done
        val words = if (isOver || what.isEmpty()) what else "$what · ${describe(record, resources)}"
        if (record.item.isIncoming) words else resources.getString(R.string.device_you, words)
    }
    val isSelected = ways.selectedComputer == paired.id && ways.selectedSession == null
    ChatRow(
        name,
        latest?.let { agoText(it.item.at, now, resources) }.orEmpty(),
        said ?: stringResource(if (isOnline) R.string.device_nothing else R.string.device_offline),
        { ComputerAvatar(paired) },
        Modifier.clip(RowShape).background(if (isSelected) palette.selected else Color.Transparent).clickable(role = Role.Button) { ways.onComputer(paired) }.semantics { selected = isSelected },
        isStrong = unseen > 0,
    ) { Badge(unseen, palette.accent) }
}

@Composable
private fun SessionRow(paired: PairedComputer, local: LocalSession, now: Long, isInProject: Boolean, showsComputer: Boolean, ways: ChatWays, onPulls: () -> Unit) {
    val resources = LocalResources.current
    val session = local.session
    val isSelected = ways.selectedComputer == paired.id && ways.selectedSession == local.key
    val access by paired.computer.state.watch { it.access }
    var isMenuOpen by remember { mutableStateOf(false) }
    // On the computer nothing is left to do something with.
    val openMenu = { isMenuOpen = true }.takeUnless { local.isGone }
    val place = if (isInProject) null else listOfNotNull(session.project?.name ?: session.folder, nameOf(paired).takeIf { showsComputer }).joinToString(" · ")
    val line = listOfNotNull(session.branch, lineOf(local, resources).ifEmpty { agentName(session.agent) }).joinToString(" · ")
    Box {
        ChatRow(
            session.title,
            agoText(session.placedAt, now, resources),
            if (place == null) line else resources.getString(R.string.line_in, place, line),
            { AgentAvatar(session, local.isGone) },
            Modifier
                .clip(RowShape)
                .background(if (isSelected) palette.selected else Color.Transparent)
                .combinedClickable(onLongClickLabel = stringResource(R.string.session_menu), onLongClick = openMenu) { ways.onSession(paired, local.key) }
                .semantics { selected = isSelected },
            lineColor(local),
            isStrong = session.isUnseen,
        ) {
            if (session.background) Icon(painterResource(R.drawable.ic_background), stringResource(R.string.background_running), Modifier.size(14.dp), palette.muted)
            if (session.pinned) Icon(painterResource(R.drawable.ic_pinned), stringResource(R.string.pinned), Modifier.size(14.dp), palette.muted)
            if (session.fullAuto) Icon(painterResource(R.drawable.ic_full_auto), stringResource(R.string.full_auto), Modifier.size(14.dp), palette.warning)
            if (session.muted) Icon(painterResource(R.drawable.ic_muted), stringResource(R.string.muted), Modifier.size(14.dp), palette.muted)
            val pulls = session.pulls?.takeUnless { local.isGone }
            // Larger than it looks, so that a finger does not open the session instead.
            if (pulls != null) Box(Modifier.clip(RowShape).clickable(role = Role.Button, onClick = onPulls).padding(horizontal = 8.dp, vertical = 4.dp)) { PullBadge(pulls) }
        }
        SessionMenu(isMenuOpen, actionsFor(session, access, isInView = isSelected), { isMenuOpen = false }) { ways.onAction(paired, local, it) }
    }
}

/** How far a session is. Empty when there is nothing to say. */
fun lineOf(local: LocalSession, resources: Resources): String {
    if (local.isGone) return resources.getString(R.string.gone)
    return when (val progress = progressOf(local.session)) {
        is Progress.Asking -> resources.getString(R.string.line_asking, progress.text)
        is Progress.Step -> resources.getString(R.string.line_step, progress.step, progress.steps, progress.text)
        is Progress.Said -> progress.text
        Progress.State -> when {
            local.session.needsUser -> resources.getString(R.string.waiting_for_you)
            local.session.state == SessionState.Idle -> ""
            else -> describe(local, 0, resources)
        }
    }
}

@Composable
fun lineColor(local: LocalSession): Color = when {
    local.isGone -> palette.muted
    local.session.needsUser -> palette.warning
    local.session.state == SessionState.Failed -> palette.danger
    else -> palette.muted
}

fun placeOf(session: Session): String = listOfNotNull(agentName(session.agent), session.folder, session.branch).filter { it.isNotEmpty() }.joinToString(" · ")
