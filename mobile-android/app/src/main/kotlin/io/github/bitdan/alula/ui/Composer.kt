package io.github.bitdan.alula.ui

import android.view.KeyEvent as SystemKeyEvent
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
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
import androidx.compose.ui.draw.clip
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
import androidx.compose.ui.res.pluralStringResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.protocol.Delivery
import io.github.bitdan.alula.protocol.QueuedMessage
import io.github.bitdan.alula.protocol.Session
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.joinDraft
import io.github.bitdan.alula.sync.modeName
import kotlinx.coroutines.flow.drop
import kotlinx.coroutines.launch

/** One line high until it is used. */
@Composable
fun Composer(computer: Computer, sessionKey: String, session: Session, isOnline: Boolean, onOptions: () -> Unit) {
    val logic = LocalLogic.current
    val scope = rememberCoroutineScope()
    val notice = rememberNotice()
    val input = remember { TextFieldState(computer.state.value.drafts[sessionKey]?.text.orEmpty()) }
    var isFocused by remember { mutableStateOf(false) }
    val isBusy = session.state == SessionState.Running || session.state == SessionState.Asking || session.state == SessionState.Preparing
    val quotes by computer.state.watch { it.drafts[sessionKey]?.quotes.orEmpty() }
    val images by computer.state.watch { it.drafts[sessionKey]?.images.orEmpty() }
    val limits by computer.state.watch { it.imageLimits }
    var isAdding by remember { mutableStateOf(false) }
    val forImages = stringResource(R.string.look_at_images)
    val hasContent = input.text.isNotBlank() || quotes.isNotEmpty() || images.isNotEmpty()
    // A picture that is not ready yet would end up in the next message.
    val canSend = hasContent && !isAdding

    LaunchedEffect(input) {
        snapshotFlow { input.text.toString() }.drop(1).collect { text -> logic.post { computer.setDraft(sessionKey, text) } }
    }
    // A question that was taken back goes in front of what is here now, which may be ahead of the draft.
    val returned by computer.state.watch { it.conversations[sessionKey]?.returned }
    var known by remember { mutableStateOf(returned) }
    LaunchedEffect(returned) {
        val question = returned?.takeIf { it !== known }?.question ?: return@LaunchedEffect
        known = returned
        input.setTextAndPlaceCursorAtEnd(joinDraft(question, input.text.toString()))
    }
    val send = { delivery: Delivery ->
        if (canSend) {
            val text = input.text.toString()
            input.clearText()
            logic.post { computer.sendDraft(sessionKey, text, delivery, forImages) }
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
        if (quotes.isNotEmpty()) Quotes(quotes) { logic.post { computer.removeQuote(sessionKey, it) } }
        if (images.isNotEmpty()) ImageStrip(images) { logic.post { computer.removeImage(sessionKey, it.id) } }
        if (isAdding) Text(stringResource(R.string.adding_images), Modifier.padding(horizontal = 8.dp), color = palette.muted, fontSize = 13.sp)
        val shape = RoundedCornerShape(26.dp)
        val isExpanded = isFocused || hasContent || isAdding
        Column(Modifier.background(palette.surface, shape).border(1.dp, palette.border, shape).padding(5.dp)) {
            Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(6.dp)) {
                // Always in the same place: the system may have ended the app behind the camera, and brings the photo back here.
                limits?.let { known ->
                    AddImages(known, known.count.toInt() - images.size, isAdding, { isAdding = it }, notice) { prepared ->
                        logic.ask { answer -> answer(computer.addImages(sessionKey, prepared)) }
                    }
                }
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
                    val label = stringResource(R.string.session_options)
                    Row(
                        Modifier.weight(1f).clip(CircleShape).clickable(onClickLabel = label, role = Role.Button, onClick = onOptions).heightIn(min = 40.dp).padding(horizontal = 12.dp),
                        Arrangement.spacedBy(5.dp),
                        Alignment.CenterVertically,
                    ) {
                        if (session.fullAuto) FullAutoMark()
                        val setup = listOfNotNull(session.model?.ifEmpty { null } ?: agentName(session.agent), session.effort, session.modeName.takeUnless { session.fullAuto })
                        Text(setup.filter { it.isNotEmpty() }.joinToString(" · "), color = palette.muted, fontSize = 13.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    }
                    buttons()
                }
            }
        }
    }
}

@Composable
private fun describeQueued(message: QueuedMessage): String {
    val images = if (message.images > 0) pluralStringResource(R.plurals.pictures, message.images, message.images) else ""
    return listOf(message.text, images).filter { it.isNotEmpty() }.joinToString(" · ")
}

/** What waits on the computer for the end of this turn. */
@Composable
private fun Queue(session: Session, isOnline: Boolean, onSendNext: () -> Unit) {
    Row(verticalAlignment = Alignment.CenterVertically, horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        Column(Modifier.weight(1f).padding(horizontal = 8.dp)) {
            val title = if (session.held) R.string.held else R.string.queued
            Text(stringResource(title, session.queue.size), color = if (session.held) palette.danger else palette.muted, fontSize = 12.sp, lineHeight = 17.sp)
            Text(describeQueued(session.queue.first()), color = palette.muted, fontSize = 12.sp, lineHeight = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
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
