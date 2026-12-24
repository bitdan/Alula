package io.github.bitdan.alula.ui

import android.view.KeyEvent as SystemKeyEvent
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.onFocusChanged
import androidx.compose.ui.input.key.Key
import androidx.compose.ui.input.key.KeyEvent
import androidx.compose.ui.input.key.KeyEventType
import androidx.compose.ui.input.key.isAltPressed
import androidx.compose.ui.input.key.isCtrlPressed
import androidx.compose.ui.input.key.isShiftPressed
import androidx.compose.ui.input.key.key
import androidx.compose.ui.input.key.onPreviewKeyEvent
import androidx.compose.ui.input.key.type
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.protocol.Delivery
import io.github.bitdan.alula.protocol.Session
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.modeName
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

/** One line high until it is used. */
@Composable
fun Composer(computer: Computer, sessionKey: String, session: Session, isOnline: Boolean) {
    val logic = LocalLogic.current
    val scope = rememberCoroutineScope()
    val notice = rememberNotice()
    val input = remember { TextFieldState(computer.state.value.drafts[sessionKey].orEmpty()) }
    var isFocused by remember { mutableStateOf(false) }
    val isBusy = session.state == SessionState.Running || session.state == SessionState.Asking || session.state == SessionState.Preparing
    val canSend = input.text.isNotBlank()

    LaunchedEffect(input) {
        snapshotFlow { input.text.toString() }.drop(1).collect { text -> logic.post { computer.setDraft(sessionKey, text) } }
    }
    val send = { delivery: Delivery ->
        val text = input.text.trim().toString()
        if (text.isNotEmpty()) {
            input.clearText()
            // The message is saved before the draft is gone.
            logic.post {
                computer.sendMessage(sessionKey, text, delivery)
                computer.setDraft(sessionKey, "")
            }
        }
    }
    val act = { action: ((ActionResult) -> Unit) -> Unit ->
        scope.launch { describe(logic.ask(action))?.let(notice) }
        Unit
    }
    val buttons = @Composable {
        if (isBusy && canSend) {
            if (session.canSteer) SideButton(stringResource(R.string.steer)) { send(Delivery.Now) }
            MainButton(stringResource(R.string.enqueue)) { send(Delivery.Queue) }
        }
        if (isBusy) {
            SymbolButton(R.drawable.ic_stop, stringResource(R.string.stop), isFilled = true, enabled = isOnline) { act { computer.stopTurn(sessionKey, it) } }
        } else {
            SymbolButton(R.drawable.ic_send, stringResource(R.string.send), isFilled = true, enabled = canSend) { send(Delivery.Queue) }
        }
    }

    Column(Modifier.padding(horizontal = 12.dp, vertical = 8.dp), Arrangement.spacedBy(6.dp)) {
        if (session.queue.isNotEmpty()) Queue(session, isOnline) { act { computer.sendNextQueued(sessionKey, it) } }
        val shape = RoundedCornerShape(26.dp)
        val isExpanded = isFocused || canSend
        Column(Modifier.background(palette.surface, shape).border(1.dp, palette.border, shape).padding(5.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                PlainField(
                    input,
                    stringResource(R.string.message_label),
                    Modifier
                        .weight(1f)
                        .onFocusChanged { isFocused = it.isFocused }
                        .onPreviewKeyEvent { event ->
                            val isSend = event.isEnterOfKeyboard && input.composition == null
                            // Also the end of the key press must not reach the text box.
                            if (isSend && event.type == KeyEventType.KeyDown && event.nativeKeyEvent.repeatCount == 0) send(Delivery.Queue)
                            isSend
                        }
                        .heightIn(min = 40.dp, max = 180.dp)
                        .padding(horizontal = 12.dp, vertical = 9.dp),
                    stringResource(R.string.placeholder),
                    TextFieldLineLimits.MultiLine(),
                    KeyboardOptions(KeyboardCapitalization.Sentences),
                )
                if (!isExpanded) buttons()
            }
            if (isExpanded) {
                Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                    Row(Modifier.weight(1f).padding(start = 12.dp), Arrangement.spacedBy(5.dp), Alignment.CenterVertically) {
                        if (session.fullAuto) Icon(painterResource(R.drawable.ic_full_auto), stringResource(R.string.full_auto), Modifier.size(16.dp), palette.warning)
                        val setup = listOfNotNull(session.model?.ifEmpty { null } ?: agentName(session.agent), session.effort, session.modeName)
                        Text(setup.filter { it.isNotEmpty() }.joinToString(" · "), color = palette.muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                        Spacer(Modifier)
                    }
                    buttons()
                }
            }
        }
    }
}

/** What waits on the computer for the end of this turn. */
@Composable
private fun Queue(session: Session, isOnline: Boolean, onSendNext: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Column(Modifier.weight(1f).padding(horizontal = 8.dp)) {
            val title = if (session.held) R.string.held else R.string.queued
            Text(stringResource(title, session.queue.size), color = if (session.held) palette.danger else palette.muted, fontSize = 12.sp, lineHeight = 17.sp)
            Text(session.queue.first().text, color = palette.muted, fontSize = 12.sp, lineHeight = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
        }
        if (session.held) SideButton(stringResource(R.string.send_next), enabled = isOnline, onClick = onSendNext)
    }
}

/** Enter of a keyboard made of keys, without another key. On the screen, Enter starts a new line. */
private val KeyEvent.isEnterOfKeyboard: Boolean
    get() {
        if ((key != Key.Enter && key != Key.NumPadEnter) || isShiftPressed || isCtrlPressed || isAltPressed) return false
        val isOnScreen = nativeKeyEvent.flags and SystemKeyEvent.FLAG_SOFT_KEYBOARD != 0
        return !isOnScreen && nativeKeyEvent.device?.isVirtual == false
    }
