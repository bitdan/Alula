package io.github.bitdan.alula.ui

import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.ComputerState
import io.github.bitdan.alula.sync.Draft
import io.github.bitdan.alula.sync.FileLink
import io.github.bitdan.alula.sync.LocalSession
import io.github.bitdan.alula.sync.NewChatStart
import io.github.bitdan.alula.sync.SessionAction
import io.github.bitdan.alula.sync.actionsFor
import io.github.bitdan.alula.sync.composeMessage
import io.github.bitdan.alula.sync.isUnseen

fun ComputerState.find(sessionKey: String?): LocalSession? = sessions.find { it.key == sessionKey }

/** Everything in here belongs to one computer and one session: compose it anew for another. [onShowList] is null when the list is next to it. */
@Composable
fun ChatPane(
    computer: Computer,
    sessionKey: String,
    onShowList: (() -> Unit)?,
    /** Goes to another session. */
    onOpen: (String) -> Unit,
    onNewChat: (NewChatStart) -> Unit,
    onAction: (LocalSession, SessionAction) -> Unit,
    onDiagnose: () -> Unit,
) {
    val logic = LocalLogic.current
    val local by computer.state.watch { it.find(sessionKey) }
    val isOnline by computer.state.watch { it.status == LinkStatus.Online }
    val access by computer.state.watch { it.access }

    DisposableEffect(computer, sessionKey) {
        logic.post { computer.openSession(sessionKey) }
        onDispose { logic.post { computer.closeSession(sessionKey) } }
    }
    val lifecycle = LocalLifecycleOwner.current
    val isUnseen = local?.session?.isUnseen == true && isOnline
    LaunchedEffect(lifecycle, isUnseen) {
        if (isUnseen) lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { logic.post { computer.markSeen(sessionKey) } }
    }

    val media = remember { MediaState() }
    if (media.isOpen) AgentMedia(computer, sessionKey, media)
    var isChoosing by remember { mutableStateOf(false) }
    var files by remember { mutableStateOf<FilesPage?>(null) }
    val canSeeFiles by computer.state.watch { it.canSeeFiles }
    var progressPage by remember { mutableStateOf<ProgressPage?>(null) }
    val progress by computer.state.watch { it.conversations[sessionKey]?.progress }
    val open = remember { { file: FileLink -> files = FilesPage.Text(file) } }
    Column {
        Header(local, access, isOnline, onShowList, { media.isOpen = true }, { files = FilesPage.List }.takeIf { canSeeFiles }, onAction) { isChoosing = true }
        StatusBanner(computer, onDiagnose)
        val canAct = access != Access.Read && local?.isGone == false
        CompositionLocalProvider(LocalMedia provides media, LocalOpenFile provides open.takeIf { canSeeFiles && canAct }) {
            Box(Modifier.weight(1f)) { ConversationView(computer, sessionKey, local, isOnline, canQuote = canAct, onOpen) }
        }
        val live = local?.takeUnless { it.isGone }
        if (live != null) ProgressStrip(progress, live.session.pulls) { progressPage = it }
        when {
            local == null -> Unit
            live == null -> UnsentDraft(computer, sessionKey)
            access == Access.Read -> {
                HorizontalDivider(color = palette.border)
                Text(stringResource(R.string.read_only), Modifier.align(Alignment.CenterHorizontally).padding(14.dp), color = palette.muted, fontSize = 14.sp)
            }
            else -> Composer(computer, sessionKey, live.session, isOnline) { isChoosing = true }
        }
    }
    val live = local?.takeUnless { it.isGone }
    files?.let { FilesView(computer, sessionKey, it) { files = null } }
    progressPage?.let { page ->
        val openPull = live?.let {
            {
                progressPage = null
                onAction(it, SessionAction.OpenPull)
            }
        }
        ProgressView(computer, sessionKey, page, openPull) { progressPage = null }
    }
    if (isChoosing && live != null) {
        val session = live.session
        val newChat = { agent: String -> onNewChat(NewChatStart(session.project, agent)) }
        SessionOptions(computer, sessionKey, session, isOnline, onClose = { isChoosing = false }, onOpen = onOpen, onNewChat = newChat) { onAction(live, it) }
    }
}

/** With words, not only a sign: whoever sees it has to know that nothing will ask first. */
@Composable
fun FullAutoMark() {
    Row(horizontalArrangement = Arrangement.spacedBy(3.dp), verticalAlignment = Alignment.CenterVertically) {
        Icon(painterResource(R.drawable.ic_full_auto), null, Modifier.size(14.dp), palette.warning)
        Text(stringResource(R.string.full_auto), color = palette.warning, fontSize = 12.sp, lineHeight = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1)
    }
}

@Composable
private fun Header(
    local: LocalSession?,
    access: Access,
    isOnline: Boolean,
    onShowList: (() -> Unit)?,
    onMedia: () -> Unit,
    onChanges: (() -> Unit)?,
    onAction: (LocalSession, SessionAction) -> Unit,
    onOptions: () -> Unit,
) {
    val session = local?.session
    val branch = session?.branch?.takeUnless { local.isGone }
    var expanded by remember(branch) { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(48.dp)) {
            if (onShowList != null) SymbolButton(R.drawable.ic_back, stringResource(R.string.sessions), onClick = onShowList)
        }
        val title = if (branch == null) Modifier else Modifier.clickable { expanded = true }
        Column(Modifier.weight(1f).then(title).padding(horizontal = 4.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(
                session?.title.orEmpty(),
                Modifier.semantics { heading() },
                fontSize = 16.sp,
                lineHeight = 22.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                if (session?.fullAuto == true) FullAutoMark()
                Text(branch ?: session?.let(::placeOf).orEmpty(), Modifier.weight(1f, fill = false), color = palette.muted, fontSize = 12.sp, lineHeight = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                if (branch != null) Icon(painterResource(R.drawable.ic_unfolded), null, Modifier.size(14.dp), palette.muted)
            }
            if (branch != null) DropdownMenu(expanded, { expanded = false }, containerColor = palette.surface) {
                Text(placeOf(local.session), Modifier.padding(horizontal = 16.dp, vertical = 8.dp), color = palette.muted)
                if (onChanges != null) MenuItem(R.string.changes, onClose = { expanded = false }, onClick = onChanges)
                val actions = actionsFor(local.session, access, isInView = true)
                for (action in actions.filter { it == SessionAction.OpenPull || it == SessionAction.RemoveTree }) {
                    MenuItem(nameOf(action), isDangerous = action.isDangerous, enabled = isOnline, onClose = { expanded = false }) { onAction(local, action) }
                }
            }
        }
        SymbolButton(R.drawable.ic_media, stringResource(R.string.browse_title), onClick = onMedia)
        if (onChanges != null && session != null && !local.isGone) SymbolButton(R.drawable.ic_changes, stringResource(R.string.changes), onClick = onChanges)
        Box(Modifier.size(48.dp)) {
            if (session != null && !local.isGone) SymbolButton(R.drawable.ic_options, stringResource(R.string.session_options), onClick = onOptions)
        }
    }
    HorizontalDivider(color = palette.border)
}

/** In place of the text box once the session has left the computer: nothing can be sent, but nothing is lost. */
@Composable
private fun UnsentDraft(computer: Computer, sessionKey: String) {
    val logic = LocalLogic.current
    val copy = rememberCopy()
    val draft by computer.state.watch { it.drafts[sessionKey] ?: Draft() }
    val text = composeMessage(draft.quotes, draft.text)
    Column {
        HorizontalDivider(color = palette.border)
        Column(Modifier.padding(14.dp), Arrangement.spacedBy(8.dp)) {
            Text(stringResource(R.string.gone_hint), color = palette.muted, fontSize = 13.sp, lineHeight = 18.sp)
            ImageStrip(draft.images)
            if (!draft.isEmpty) {
                Text(text, fontSize = 15.sp, lineHeight = 22.sp, maxLines = 6, overflow = TextOverflow.Ellipsis)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    if (text.isNotEmpty()) SideButton(stringResource(R.string.copy_draft)) { copy(text) }
                    PlainButton(stringResource(R.string.delete_draft)) { logic.post { computer.deleteDraft(sessionKey) } }
                }
            }
        }
    }
}
