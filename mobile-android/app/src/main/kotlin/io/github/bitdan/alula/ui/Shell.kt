package io.github.bitdan.alula.ui

import androidx.activity.compose.BackHandler
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.windowInsetsPadding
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
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.notify.InView
import io.github.bitdan.alula.notify.SessionPlace
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.sync.NewChatStart
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.PairedComputers
import io.github.bitdan.alula.sync.PairedState

/** From this width on, the list and the conversation are next to each other. */
private val TwoPanes = 600.dp

/** The sessions and one conversation, next to each other or one at a time. [onLook] hears which of them the user sees. */
@Composable
fun Shell(
    paired: PairedComputers,
    state: PairedState,
    selected: PairedComputer,
    onLook: (InView) -> Unit,
    onAddComputer: () -> Unit,
    onTransfer: () -> Unit,
) {
    val logic = LocalLogic.current
    val computer = selected.computer
    val sessionKey = state.lastSessions[selected.id]
    val isKnown by computer.state.watch(sessionKey) { it.find(sessionKey) != null || sessionKey in it.conversations }
    val shownKey = sessionKey?.takeIf { isKnown }
    var isListOpen by rememberSaveable { mutableStateOf(shownKey == null) }
    var isSettingsOpen by rememberSaveable { mutableStateOf(false) }
    var isDiagnosing by rememberSaveable { mutableStateOf(false) }
    val listMemory = remember { SessionListMemory() }
    val canStart by computer.state.watch { it.access != Access.Read }
    var isArchiveOpen by rememberSaveable { mutableStateOf(false) }
    var newChat by remember { mutableStateOf<NewChatStart?>(null) }
    val open = { key: String ->
        logic.post { paired.rememberSession(selected.id, key) }
        isListOpen = false
        isArchiveOpen = false
    }

    val actions = rememberSessionActions(computer, open, onLeave = { key -> if (key == shownKey) isListOpen = true })

    AskToNotify(state.settings)
    LaunchedEffect(state.isOpening) {
        if (!state.isOpening) return@LaunchedEffect
        isListOpen = false
        isSettingsOpen = false
        isDiagnosing = false
        isArchiveOpen = false
        newChat = null
        logic.post(paired::sessionOpened)
    }

    BoxWithConstraints(Modifier.fillMaxSize()) {
        val hasTwoPanes = maxWidth >= TwoPanes
        val isListShown = hasTwoPanes || isListOpen || shownKey == null
        val sidebar = if (hasTwoPanes) Modifier.width((maxWidth * 0.34f).coerceIn(220.dp, 340.dp)) else Modifier.fillMaxWidth()
        val inView = if (isListShown) InView.Everything else InView.Only(SessionPlace(selected.id, shownKey))
        LaunchedEffect(inView) { onLook(inView) }
        BackHandler(enabled = !isListShown) { isListOpen = true }
        Row(Modifier.fillMaxSize()) {
            if (isListShown) {
                val sides = if (hasTwoPanes) WindowInsetsSides.Start else WindowInsetsSides.Horizontal
                Box(
                    sidebar
                        .fillMaxHeight()
                        .background(palette.grouped)
                        .windowInsetsPadding(WindowInsets.safeDrawing.only(sides + WindowInsetsSides.Vertical)),
                ) {
                    SessionList(
                        selected = selected,
                        memory = listMemory,
                        selectedKey = shownKey.takeIf { hasTwoPanes },
                        // The conversation next to it says so already.
                        showsStatus = !hasTwoPanes || shownKey == null,
                        onSelect = open,
                        onAction = actions::choose,
                        onArchive = { isArchiveOpen = true },
                        onTransfer = onTransfer,
                        onNewChat = { start: NewChatStart -> newChat = start }.takeIf { canStart },
                        onSettings = { isSettingsOpen = true },
                        onDiagnose = { isDiagnosing = true },
                    )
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
                    if (shownKey == null) {
                        Text(stringResource(R.string.choose_session), color = palette.muted)
                    } else {
                        key(selected.id, shownKey) {
                            ChatPane(
                                computer,
                                shownKey,
                                onShowList = if (hasTwoPanes) null else ({ isListOpen = true }),
                                onOpen = open,
                                onNewChat = { newChat = it },
                                onAction = actions::choose,
                                onDiagnose = { isDiagnosing = true },
                            )
                        }
                    }
                }
            }
        }
    }
    newChat?.let { start -> NewChatSheet(computer, start, onClose = { newChat = null }, onOpen = open) }
    if (isArchiveOpen) {
        val close = { isArchiveOpen = false }
        Sheet(stringResource(R.string.archived), close) { ArchivePage(computer, actions) }
    }
    if (isDiagnosing) {
        val close = { isDiagnosing = false }
        Sheet(stringResource(R.string.diagnosis), close) { DiagnosisPage(paired, selected) }
    }
    if (isSettingsOpen) Settings(paired, state, selected, onAddComputer, onClose = { isSettingsOpen = false })
}
