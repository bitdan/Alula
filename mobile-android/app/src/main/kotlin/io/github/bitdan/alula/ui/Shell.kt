package io.github.bitdan.alula.ui

import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.material3.VerticalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.notify.InView
import io.github.bitdan.alula.notify.SessionPlace
import io.github.bitdan.alula.sync.LocalSession
import io.github.bitdan.alula.sync.NewChatStart
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.PairedComputers
import io.github.bitdan.alula.sync.PairedState
import io.github.bitdan.alula.sync.SessionAction

/** From this width on, the list and the conversation are next to each other. */
private val TwoPanes = 600.dp

private enum class Tab(@param:StringRes val title: Int, @param:DrawableRes val icon: Int) {
    Chats(R.string.chats, R.drawable.ic_chats),
    Overview(R.string.overview, R.drawable.ic_overview),
    Settings(R.string.settings, R.drawable.ic_settings),
}

/** What covers the list, or is next to it. */
private enum class Pane { None, Session, Computer }

private class NewChatRequest(val paired: PairedComputer, val start: NewChatStart, val first: NewChatFirst? = null)

/** The lists and one chat, next to each other or one at a time. [onLook] hears which of them the user sees. */
@Composable
fun Shell(
    paired: PairedComputers,
    state: PairedState,
    selected: PairedComputer,
    onLook: (InView) -> Unit,
    onAddComputer: () -> Unit,
    /** Goes to the chat with this computer, where something was just sent to. */
    sharedWith: String?,
    onSharedShown: () -> Unit,
) {
    val logic = LocalLogic.current
    val sessionKey = state.lastSessions[selected.id]
    val isKnown by selected.computer.state.watch(sessionKey) { it.find(sessionKey) != null || sessionKey in it.conversations }
    val shownKey = sessionKey?.takeIf { isKnown }
    var tab by rememberSaveable { mutableStateOf(Tab.Chats) }
    var projectOf by rememberSaveable { mutableStateOf<String?>(null) }
    var projectKey by rememberSaveable { mutableStateOf("") }
    var settingsPage by rememberSaveable { mutableStateOf<SettingsPage?>(null) }
    var pane by rememberSaveable { mutableStateOf(Pane.None) }
    var diagnosed by rememberSaveable { mutableStateOf<String?>(null) }
    var archiveOf by rememberSaveable { mutableStateOf<String?>(null) }
    var isChoosingChat by rememberSaveable { mutableStateOf(false) }
    var newChat by remember { mutableStateOf<NewChatRequest?>(null) }
    val listMemory = remember { ChatListMemory() }
    val projectMemory = remember(projectOf, projectKey) { ChatListMemory() }
    val archiveMemory = remember(archiveOf) { ChatListMemory() }

    val open = { one: PairedComputer, key: String ->
        logic.post {
            paired.select(one.id)
            paired.rememberSession(one.id, key)
        }
        pane = Pane.Session
        archiveOf = null
    }
    val openComputer = { one: PairedComputer ->
        logic.post { paired.select(one.id) }
        pane = Pane.Computer
        isChoosingChat = false
    }
    // Each has dialogs of its own, which stay while the lists change.
    val actions = state.computers.associate { one ->
        key(one.id) {
            one.id to rememberSessionActions(one.computer, { open(one, it) }, onLeave = { left -> if (one.id == selected.id && left == shownKey && pane == Pane.Session) pane = Pane.None })
        }
    }
    val act = { one: PairedComputer, local: LocalSession, action: SessionAction -> actions[one.id]?.choose(local, action) ?: Unit }

    AskToNotify(state.settings)
    LaunchedEffect(state.isOpening) {
        if (!state.isOpening) return@LaunchedEffect
        pane = if (state.opensComputer) Pane.Computer else Pane.Session
        diagnosed = null
        archiveOf = null
        isChoosingChat = false
        newChat = null
        logic.post(paired::sessionOpened)
    }
    LaunchedEffect(sharedWith) {
        state.computers.find { it.id == sharedWith }?.let(openComputer)
        if (sharedWith != null) onSharedShown()
    }

    BoxWithConstraints(Modifier.fillMaxSize()) {
        val hasTwoPanes = maxWidth >= TwoPanes
        // With room for both there is always a chat, if only the last one.
        val shown = when (pane) {
            Pane.Computer -> Pane.Computer
            else -> if (shownKey != null && (hasTwoPanes || pane == Pane.Session)) Pane.Session else Pane.None
        }
        val isListShown = hasTwoPanes || shown == Pane.None
        val sidebar = if (hasTwoPanes) Modifier.width((maxWidth * 0.36f).coerceIn(240.dp, 360.dp)) else Modifier.fillMaxWidth()
        val inView = when {
            isListShown && tab == Tab.Chats -> InView.Everything
            shown == Pane.None -> InView.Nothing
            shown == Pane.Computer -> InView.Chat(selected.id)
            else -> InView.Only(SessionPlace(selected.id, shownKey.orEmpty()))
        }
        LaunchedEffect(inView) { onLook(inView) }
        val showList = { pane = Pane.None }
        BackHandler(enabled = !isListShown, showList)
        Row(Modifier.fillMaxSize()) {
            if (isListShown) {
                val sides = if (hasTwoPanes) WindowInsetsSides.Start else WindowInsetsSides.Horizontal
                Column(
                    sidebar
                        .fillMaxHeight()
                        .background(palette.grouped)
                        .windowInsetsPadding(WindowInsets.safeDrawing.only(sides + WindowInsetsSides.Vertical)),
                ) {
                    val ways = ChatWays(
                        selectedComputer = selected.id.takeIf { hasTwoPanes && shown != Pane.None },
                        selectedSession = shownKey.takeIf { shown == Pane.Session },
                        onSession = open,
                        onComputer = openComputer,
                        onProject = {
                            projectOf = it?.computer
                            projectKey = it?.key.orEmpty()
                        },
                        onAction = act,
                        onArchive = { archiveOf = it.id },
                        onNew = { one, start -> if (start == null) isChoosingChat = true else newChat = NewChatRequest(one, start) },
                        onDiagnose = { diagnosed = it.id },
                    )
                    // The chat next to it says so already.
                    val showsStatus = !hasTwoPanes || shown == Pane.None
                    BackHandler(enabled = tab != Tab.Chats && !(tab == Tab.Settings && settingsPage != null)) { tab = Tab.Chats }
                    val project = projectOf?.takeIf { id -> state.computers.any { it.id == id } }?.let { ProjectPlace(it, projectKey) }
                    Box(Modifier.weight(1f)) {
                        when (tab) {
                            Tab.Chats -> {
                                val archived = state.computers.find { it.id == archiveOf }
                                if (archived == null) {
                                    ChatList(state, selected, if (project == null) listMemory else projectMemory, project, showsStatus, ways)
                                } else {
                                    ArchivePage(archived.computer, actions.getValue(archived.id), project?.key, archiveMemory) { archiveOf = null }
                                }
                            }
                            Tab.Overview -> OverviewPage(state, selected, showsStatus, ways)
                            Tab.Settings -> SettingsPages(paired, state, settingsPage, { settingsPage = it }, onAddComputer) { diagnosed = it.id }
                        }
                    }
                    TabBar(tab, waitingOn(state)) { next ->
                        // Once more leads back to the first page.
                        if (next == Tab.Chats && tab == next) {
                            archiveOf = null
                            projectOf = null
                            listMemory.endSearch()
                        }
                        if (next == Tab.Settings) settingsPage = null
                        tab = next
                    }
                }
                if (hasTwoPanes) VerticalDivider(color = palette.border)
            }
            if (hasTwoPanes || !isListShown) {
                val sides = if (hasTwoPanes) WindowInsetsSides.End else WindowInsetsSides.Horizontal
                Box(
                    Modifier
                        .weight(1f)
                        .fillMaxHeight()
                        .windowInsetsPadding(WindowInsets.safeDrawing.only(sides + WindowInsetsSides.Vertical)),
                    contentAlignment = Alignment.Center,
                ) {
                    val back = if (hasTwoPanes) null else showList
                    ForwardHost(state.computers) {
                        when {
                            shown == Pane.Computer -> key(selected.id) { ComputerPane(selected, back) { logic.post { paired.markReceivedSeen(selected.id) } } }
                            shownKey == null -> Text(stringResource(R.string.choose_session), color = palette.muted)
                            else -> key(selected.id, shownKey) {
                                ChatPane(
                                    selected.computer,
                                    shownKey,
                                    onShowList = back,
                                    onOpen = { open(selected, it) },
                                    onNewChat = { newChat = NewChatRequest(selected, it) },
                                    onAction = { local, action -> act(selected, local, action) },
                                    onDiagnose = { diagnosed = selected.id },
                                )
                            }
                        }
                    }
                }
            }
        }
    }
    if (isChoosingChat) {
        NewChatPicker(
            state,
            selected,
            onClose = { isChoosingChat = false },
            onAgent = { one, start, first ->
                isChoosingChat = false
                newChat = NewChatRequest(one, start, first)
            },
            onComputer = openComputer,
            onAddComputer = {
                isChoosingChat = false
                onAddComputer()
            },
        )
    }
    newChat?.let { request -> NewChatSheet(request.paired, request.start, request.first, onClose = { newChat = null }) { open(request.paired, it) } }
    state.computers.find { it.id == diagnosed }?.let { one ->
        val close = { diagnosed = null }
        Sheet(stringResource(R.string.diagnosis), close) { DiagnosisPage(paired, one) }
    }
}

@Composable
private fun TabBar(tab: Tab, waiting: Int, onChoose: (Tab) -> Unit) = Column {
    HorizontalDivider(color = palette.border)
    Row(Modifier.fillMaxWidth().selectableGroup()) {
        for (one in Tab.entries) {
            val color = if (one == tab) palette.accent else palette.muted
            val label = if (one == Tab.Overview && waiting > 0) stringResource(R.string.session_asking, waiting) else null
            Column(
                Modifier
                    .weight(1f)
                    .selectable(one == tab, role = Role.Tab) { onChoose(one) }
                    .semantics { if (label != null) stateDescription = label }
                    .heightIn(min = 56.dp)
                    .padding(vertical = 7.dp),
                Arrangement.Center,
                Alignment.CenterHorizontally,
            ) {
                Box {
                    Icon(painterResource(one.icon), null, Modifier.size(24.dp), color)
                    if (one == Tab.Overview) Box(Modifier.align(Alignment.TopEnd).offset(x = 12.dp, y = (-5).dp).clearAndSetSemantics {}) { Badge(waiting, palette.warning) }
                }
                Text(stringResource(one.title), color = color, fontSize = 12.sp, lineHeight = 17.sp, maxLines = 1)
            }
        }
    }
}
