package io.github.bitdan.alula.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.platform.LogicThread
import io.github.bitdan.alula.protocol.Ability
import io.github.bitdan.alula.protocol.ArchivedSession
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.LocalSession
import io.github.bitdan.alula.sync.SendState
import io.github.bitdan.alula.sync.SessionAction
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.launch

// What can be done with a whole session, from the list, from its options and from the archive.

/** What is about to be deleted, listed or archived. */
private data class Doomed(
    val title: String,
    val agent: String,
    val hasRecord: Boolean,
    val hasTree: Boolean,
    val hasUnsent: Boolean,
    val hasBackground: Boolean,
    val canForever: Boolean,
    val delete: (forever: Boolean, isWarned: Boolean, onResult: (ActionResult) -> Unit) -> Unit,
)

/**
 * Carries out what the menus offer. One for the whole screen: the row or page that asked may be gone
 * long before the computer has an answer.
 */
class SessionActions(
    private val computer: Computer,
    private val logic: LogicThread,
    private val scope: CoroutineScope,
    private val notice: (Int) -> Unit,
    private val onOpen: (String) -> Unit,
    /** The session is about to leave the list, so nobody should look at it any more. */
    private val onLeave: (String) -> Unit,
) {
    private var renaming by mutableStateOf<LocalSession?>(null)
    private var archiving by mutableStateOf<LocalSession?>(null)
    private var doomed by mutableStateOf<Doomed?>(null)
    private var openingPull by mutableStateOf<LocalSession?>(null)
    private var openedPull by mutableStateOf<Pair<String, String>?>(null)
    private var removingTree by mutableStateOf<LocalSession?>(null)

    /** Goes up when the archive may have changed. */
    var archiveChanges by mutableIntStateOf(0)
        private set

    fun choose(local: LocalSession, action: SessionAction) {
        val key = local.key
        when (action) {
            SessionAction.Pin, SessionAction.Unpin -> run { computer.setPinned(key, action == SessionAction.Pin, it) }
            SessionAction.MarkUnread, SessionAction.MarkSeen -> run { computer.setUnread(key, action == SessionAction.MarkUnread, it) }
            SessionAction.Mute, SessionAction.Unmute -> run { computer.setMuted(key, action == SessionAction.Mute, it) }
            SessionAction.Rename -> renaming = local
            SessionAction.Fork -> open { computer.forkWhole(key, it) }
            SessionAction.OpenPull -> openingPull = local
            SessionAction.RemoveTree -> removingTree = local
            SessionAction.Archive -> if (local.session.background) archiving = local else archive(local, isWarned = false)
            SessionAction.Delete -> askToDelete(local)
        }
    }

    private fun archive(local: LocalSession, isWarned: Boolean) {
        onLeave(local.key)
        run(onBackground = { archiving = local }) { computer.archiveSession(local.key, isWarned, it) }
    }

    fun restore(archived: ArchivedSession, opens: Boolean): Unit = open(opens) { computer.restoreArchived(archived.record, it) }

    fun askToDelete(archived: ArchivedSession) {
        doomed = Doomed(
            archived.title,
            archived.agent,
            hasRecord = true,
            hasTree = archived.branch != null,
            hasUnsent = hasUnsent(computer.state.value.sessions.find { it.isGone && it.session.record == archived.record }?.key),
            hasBackground = false,
            canForever = Ability.DeleteForever in archived.abilities,
        ) { forever, _, onResult -> computer.deleteArchived(archived.record, forever, onResult) }
    }

    private fun askToDelete(local: LocalSession) {
        val session = local.session
        doomed = Doomed(
            session.title,
            session.agent,
            hasRecord = session.record != null,
            hasTree = session.branch != null,
            hasUnsent = hasUnsent(local.key),
            hasBackground = session.background,
            canForever = Ability.DeleteForever in session.abilities,
        ) { forever, isWarned, onResult ->
            onLeave(local.key)
            computer.deleteSession(local.key, forever, isWarned, onResult)
        }
    }

    private fun hasUnsent(key: String?): Boolean {
        val state = computer.state.value
        return key in state.drafts || state.outbox.any { it.sessionKey == key && it.state != SendState.Delivered }
    }

    /** [onBackground]: a background task has started that the user was not told about, so ask again. */
    private fun run(@StringRes whenFailed: Int = R.string.error_failed, onBackground: (() -> Unit)? = null, action: ((ActionResult) -> Unit) -> Unit) {
        scope.launch {
            val result = logic.ask(action)
            archiveChanges += 1
            when {
                result == ActionResult.Refused(ErrorCode.BackgroundRunning) && onBackground != null -> onBackground()
                result == ActionResult.Refused(ErrorCode.Failed) -> notice(whenFailed)
                else -> describe(result)?.let(notice)
            }
        }
    }

    private fun open(opens: Boolean = true, action: ((Answer<String>) -> Unit) -> Unit) {
        scope.launch {
            val answer = logic.ask(action)
            archiveChanges += 1
            when (answer) {
                is Answer.Got -> if (opens) onOpen(answer.value)
                is Answer.Failed -> describe(answer.result)?.let(notice)
            }
        }
    }

    @Composable
    internal fun Dialogs() {
        openingPull?.let { local ->
            OpenPullView(computer, local.key, onClose = { openingPull = null }) { url ->
                openingPull = null
                openedPull = local.key to url
            }
        }
        openedPull?.let { (key, url) -> ProgressView(computer, key, ProgressPage.Pull(url)) { openedPull = null } }
        removingTree?.let { local ->
            RemoveTreeSheet(computer, local, hasUnsent(local.key), onClose = { removingTree = null }) { onLeave(local.key) }
        }
        renaming?.let { local ->
            RenameDialog(local.session.title, onClose = { renaming = null }) { name -> run { computer.renameSession(local.key, name, it) } }
        }
        archiving?.let { local ->
            ArchiveDialog(local.session.title, onClose = { archiving = null }) { archive(local, isWarned = true) }
        }
        doomed?.let { one ->
            DeleteDialog(one, onClose = { doomed = null }) { forever ->
                run(R.string.delete_failed, onBackground = { doomed = one.copy(hasBackground = true) }) { one.delete(forever, one.hasBackground, it) }
            }
        }
    }
}

/** With the dialogs that some actions need, so it has to stay on the screen. */
@Composable
fun rememberSessionActions(computer: Computer, onOpen: (String) -> Unit, onLeave: (String) -> Unit): SessionActions {
    val logic = LocalLogic.current
    val scope = rememberCoroutineScope()
    val notice = rememberNotice()
    val open by rememberUpdatedState(onOpen)
    val leave by rememberUpdatedState(onLeave)
    val actions = remember(computer) { SessionActions(computer, logic, scope, notice, { open(it) }, { leave(it) }) }
    actions.Dialogs()
    return actions
}

@StringRes
fun nameOf(action: SessionAction): Int = when (action) {
    SessionAction.Pin -> R.string.pin
    SessionAction.Unpin -> R.string.unpin
    SessionAction.MarkUnread -> R.string.mark_unread
    SessionAction.MarkSeen -> R.string.mark_seen
    SessionAction.Rename -> R.string.rename
    SessionAction.Fork -> R.string.fork_whole
    SessionAction.OpenPull -> R.string.open_pull
    SessionAction.RemoveTree -> R.string.remove_tree
    SessionAction.Mute -> R.string.mute
    SessionAction.Unmute -> R.string.unmute
    SessionAction.Archive -> R.string.archive
    SessionAction.Delete -> R.string.delete_session
}

val SessionAction.isDangerous: Boolean get() = this == SessionAction.Delete || this == SessionAction.RemoveTree

@Composable
fun SessionMenu(isOpen: Boolean, actions: List<SessionAction>, onClose: () -> Unit, onChoose: (SessionAction) -> Unit) {
    DropdownMenu(isOpen, onClose, containerColor = palette.surface) {
        for (action in actions) MenuItem(nameOf(action), isDangerous = action.isDangerous, onClose = onClose) { onChoose(action) }
    }
}

@Composable
fun MenuItem(
    @StringRes label: Int,
    isDangerous: Boolean = false,
    enabled: Boolean = true,
    /** Why it cannot be chosen. */
    @StringRes note: Int? = null,
    onClose: () -> Unit,
    onClick: () -> Unit,
) {
    val color = if (!enabled) palette.muted else if (isDangerous) palette.danger else palette.text
    DropdownMenuItem(
        {
            Column {
                Text(stringResource(label), color = color)
                if (note != null) Text(stringResource(note), Modifier.widthIn(max = 220.dp), color = palette.muted, fontSize = 13.sp, lineHeight = 18.sp)
            }
        },
        {
            onClose()
            onClick()
        },
        enabled = enabled,
    )
}

@Composable
private fun RenameDialog(title: String, onClose: () -> Unit, onRename: (String) -> Unit) {
    val name = rememberTextFieldState(title)
    AlertDialog(
        onDismissRequest = onClose,
        confirmButton = {
            PlainButton(stringResource(R.string.save)) {
                onClose()
                if (name.text.toString() != title) onRename(name.text.toString())
            }
        },
        dismissButton = { PlainButton(stringResource(R.string.cancel), onClick = onClose) },
        title = { Text(stringResource(R.string.rename_session)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                Field(name, R.string.session_name)
                Text(stringResource(R.string.rename_hint), color = palette.muted)
            }
        },
        containerColor = palette.surface,
    )
}

/** Only when something would stop: archiving can be undone, that cannot. */
@Composable
private fun ArchiveDialog(title: String, onClose: () -> Unit, onArchive: () -> Unit) {
    AlertDialog(
        onDismissRequest = onClose,
        confirmButton = {
            PlainButton(stringResource(R.string.archive), color = palette.danger) {
                onClose()
                onArchive()
            }
        },
        dismissButton = { PlainButton(stringResource(R.string.cancel), onClick = onClose) },
        title = { Text(stringResource(R.string.archive_confirm, title)) },
        text = { Text(stringResource(R.string.archive_background)) },
        containerColor = palette.surface,
    )
}

/** Says which one it is and what stays, like on the computer: nothing brings it back. */
@Composable
private fun DeleteDialog(doomed: Doomed, onClose: () -> Unit, onDelete: (forever: Boolean) -> Unit) {
    val delete = { forever: Boolean ->
        onClose()
        onDelete(forever)
    }
    val agent = agentName(doomed.agent)
    val what = when {
        !doomed.hasRecord -> stringResource(R.string.delete_unsaved)
        doomed.canForever -> stringResource(R.string.delete_forever_detail, agent)
        else -> stringResource(R.string.delete_list_detail, agent)
    }
    AlertDialog(
        onDismissRequest = onClose,
        confirmButton = {
            if (doomed.canForever) PlainButton(stringResource(R.string.delete_forever), color = palette.danger) { delete(true) }
            PlainButton(stringResource(R.string.remove_from_list), color = palette.danger) { delete(false) }
        },
        dismissButton = { PlainButton(stringResource(R.string.cancel), onClick = onClose) },
        title = { Text(stringResource(R.string.delete_confirm, doomed.title)) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
                if (doomed.hasBackground) Text(stringResource(R.string.delete_background))
                Text(what)
                if (doomed.hasTree) Text(stringResource(R.string.delete_keeps_tree))
                if (doomed.hasUnsent) Text(stringResource(R.string.delete_unsent))
            }
        },
        containerColor = palette.surface,
    )
}
