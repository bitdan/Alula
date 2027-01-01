package io.github.bitdan.alula.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.Entry
import io.github.bitdan.alula.protocol.StopReason
import io.github.bitdan.alula.protocol.TreeCheck
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.LocalSession
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// Going back in a conversation and removing a worktree: nothing brings back what is lost, so both ask first.

/** After this long, the computer may be waiting for somebody in front of it. */
private const val PERHAPS_ASKING_AFTER = 10_000L

/** [count] questions go, with all that came after them. */
@Composable
fun RevertDialog(computer: Computer, sessionKey: String, question: Entry, count: Int, enabled: Boolean, onClose: () -> Unit) {
    val logic = LocalLogic.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    var isReverting by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<String?>(null) }
    AlertDialog(
        onDismissRequest = { if (!isReverting) onClose() },
        confirmButton = {
            PlainButton(stringResource(R.string.revert), enabled = enabled && !isReverting, color = if (enabled && !isReverting) palette.danger else palette.muted) {
                isReverting = true
                failure = null
                scope.launch {
                    val result = logic.ask<ActionResult> { computer.revertSession(sessionKey, question.id, it) }
                    isReverting = false
                    if (result == ActionResult.Done) onClose() else failure = describe(result, resources, R.string.revert_gone)
                }
            }
        },
        dismissButton = { PlainButton(stringResource(R.string.cancel), enabled = !isReverting, onClick = onClose) },
        title = { Text(stringResource(R.string.revert_confirm)) },
        text = {
            Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                Text(question.text, maxLines = 4, overflow = TextOverflow.Ellipsis, fontWeight = FontWeight.SemiBold)
                Text(stringResource(R.string.revert_detail, count))
                Text(stringResource(R.string.revert_keeps_files))
                if (isReverting) Progressing(R.string.reverting)
                failure?.let { Failure(it) }
            }
        },
        containerColor = palette.surface,
    )
}

/** First what would be lost, then which way, then a last question. [onRemoved]: the session is gone. */
@Composable
fun RemoveTreeSheet(computer: Computer, local: LocalSession, hasUnsent: Boolean, onClose: () -> Unit, onRemoved: () -> Unit) {
    val logic = LocalLogic.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val isOnline by computer.state.watch { it.status == LinkStatus.Online }
    var looks by remember { mutableIntStateOf(0) }
    var check by remember { mutableStateOf<TreeCheck?>(null) }
    var failure by remember { mutableStateOf<String?>(null) }
    /** Whether the branch goes too, once that was chosen. */
    var chosen by remember { mutableStateOf<Boolean?>(null) }
    var isRemoving by remember { mutableStateOf(false) }
    var isPerhapsAsking by remember { mutableStateOf(false) }
    var isGone by remember { mutableStateOf(false) }
    var isLooking by remember { mutableStateOf(false) }

    LaunchedEffect(looks, isOnline) {
        if (!isOnline || check != null || isRemoving || isGone) return@LaunchedEffect
        isLooking = true
        when (val answer = logic.ask<Answer<TreeCheck>> { computer.checkTree(local.key, it) }) {
            is Answer.Got -> check = answer.value
            is Answer.Failed -> failure = describe(answer.result, resources)
        }
        isLooking = false
    }
    LaunchedEffect(isRemoving) {
        isPerhapsAsking = false
        if (!isRemoving || check?.goesToTrash != true) return@LaunchedEffect
        delay(PERHAPS_ASKING_AFTER)
        isPerhapsAsking = true
    }
    val remove = { seen: TreeCheck, deletesBranch: Boolean ->
        isRemoving = true
        failure = null
        scope.launch {
            val result = logic.ask<ActionResult> { computer.removeTree(local.key, seen.mark, deletesBranch, it) }
            isRemoving = false
            val why = (result as? ActionResult.Stopped)?.stop?.why
            if (result == ActionResult.Done) {
                onRemoved()
                onClose()
                return@launch
            }
            failure = if (result == ActionResult.Lost) resources.getString(R.string.tree_lost) else describe(result, resources)
            if (why?.isRemoved == true) {
                isGone = true
                onRemoved()
            }
            // What was seen counts only once.
            check = null
            if (why == StopReason.Changed) looks += 1
        }
        Unit
    }
    val seen = check
    Sheet(stringResource(R.string.remove_tree), onClose) {
        SheetPage {
            Text(local.session.title, fontSize = 16.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold)
            failure?.let { Failure(it) }
            when {
                isRemoving -> {
                    Progressing(R.string.tree_removing)
                    if (isPerhapsAsking) Warning(stringResource(R.string.tree_perhaps_asking))
                }
                isGone -> SideButton(stringResource(R.string.close), onClick = onClose)
                seen != null -> {
                    Losses(seen, hasUnsent)
                    Group {
                        GroupRow(stringResource(R.string.tree_keep_branch), enabled = isOnline, isDangerous = true) { chosen = false }
                        if (seen.canDeleteBranch) {
                            GroupLine()
                            GroupRow(
                                stringResource(R.string.tree_delete_branch),
                                note = stringResource(R.string.tree_branch_lost).takeIf { seen.losesBranch },
                                enabled = isOnline,
                                isDangerous = true,
                            ) { chosen = true }
                        }
                    }
                }
                isLooking || failure == null -> Progressing(if (isOnline) R.string.tree_checking else R.string.error_offline)
                else -> SideButton(stringResource(R.string.look_again), enabled = isOnline) {
                    failure = null
                    looks += 1
                }
            }
        }
    }
    val deletesBranch = chosen
    if (seen != null && deletesBranch != null) {
        AlertDialog(
            onDismissRequest = { chosen = null },
            confirmButton = {
                PlainButton(stringResource(if (deletesBranch) R.string.tree_delete_branch else R.string.tree_keep_branch), color = palette.danger) {
                    chosen = null
                    remove(seen, deletesBranch)
                }
            },
            dismissButton = { PlainButton(stringResource(R.string.cancel)) { chosen = null } },
            title = { Text(stringResource(R.string.tree_confirm)) },
            text = {
                Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                    Losses(seen, hasUnsent)
                    if (deletesBranch) Text(stringResource(if (seen.losesBranch) R.string.tree_branch_lost else R.string.tree_branch_goes))
                }
            },
            containerColor = palette.surface,
        )
    }
}

/** What goes, the worst in another colour. */
@Composable
private fun Losses(seen: TreeCheck, hasUnsent: Boolean) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    if (seen.goesToTrash) Say(stringResource(R.string.tree_to_trash)) else State(stringResource(R.string.tree_for_good), palette.danger)
    if (seen.changed > 0) Warning(stringResource(R.string.tree_changed, seen.changed))
    if (seen.untracked > 0) Warning(stringResource(R.string.tree_untracked, seen.untracked))
    if (seen.ignored > 0) Warning(stringResource(R.string.tree_ignored, seen.ignored))
    if (seen.hidden > 0) Warning(stringResource(R.string.tree_hidden, seen.hidden))
    if (seen.localOnly > 0) Warning(stringResource(R.string.tree_local_only, seen.localOnly))
    if (seen.unreachable > 0) Warning(stringResource(R.string.tree_unreachable, seen.unreachable))
    if (seen.hasBackground) Warning(stringResource(R.string.tree_background))
    seen.branch?.let { Say(stringResource(if (seen.isMerged) R.string.tree_merged else R.string.tree_not_merged, it)) }
    seen.kept?.let { Say(it) }
    if (seen.sessions > 1) Say(stringResource(R.string.tree_sessions, seen.sessions))
    if (hasUnsent) Warning(stringResource(R.string.delete_unsent))
}

@Composable
private fun Say(text: String) = Text(text, fontSize = 14.sp, lineHeight = 20.sp)
