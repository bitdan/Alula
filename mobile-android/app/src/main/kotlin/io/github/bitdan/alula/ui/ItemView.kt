package io.github.bitdan.alula.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.DisableSelection
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.hapticfeedback.HapticFeedbackType
import androidx.compose.ui.platform.LocalHapticFeedback
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import io.github.bitdan.alula.R
import io.github.bitdan.alula.protocol.Entry
import io.github.bitdan.alula.protocol.EntryImage
import io.github.bitdan.alula.protocol.ToolDetail
import io.github.bitdan.alula.protocol.ToolFormat
import io.github.bitdan.alula.protocol.ToolState
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.FileLink
import io.github.bitdan.alula.sync.OutgoingMessage
import io.github.bitdan.alula.sync.SendState
import io.github.bitdan.alula.sync.splitIntoChunks
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

class ItemActions(
    val computer: Computer,
    val sessionKey: String,
    val showAll: suspend (Entry) -> Unit,
    val retry: (String) -> Unit,
    val discard: (String) -> Unit,
    val useFull: (Entry, (Entry) -> Unit) -> Unit,
    /** Copies or forwards all answers of the turn that ends with this one. */
    val useAnswer: (Entry, Boolean) -> Unit,
    val fork: (Entry) -> Unit,
    val quote: (String) -> Unit,
    /** Asks before the conversation goes back to before this question. */
    val revert: (Entry) -> Unit,
)

/** Whether a conversation can go back to before a question: not at all, not at the moment, or now. */
val LocalCanQuote = compositionLocalOf { false }
val LocalRevert = compositionLocalOf { ForkState.Hidden }

/** Whether a session can be forked after an answer: not at all, not at the moment, or now. */
enum class ForkState { Hidden, Disabled, Enabled }

/** A longer diff starts folded. */
private const val DIFF_LINES = 16

@Composable
fun ItemView(item: ChatItem, isOnline: Boolean, actions: ItemActions, fork: ForkState = ForkState.Hidden) {
    when (item) {
        is ChatItem.Question, is ChatItem.Answer, is ChatItem.Remark, is ChatItem.Tool, is ChatItem.Asked -> Content(item, actions)
        // Words of the app, which nobody wants in what they copy.
        else -> DisableSelection { Around(item, isOnline, actions, fork) }
    }
}

@Composable
private fun Content(item: ChatItem, actions: ItemActions) {
    when (item) {
        is ChatItem.Question -> QuestionView(item.entry, actions)
        is ChatItem.Answer -> Column {
            if (item.isPlan && item.part.index == 0) {
                DisableSelection {
                    Text(stringResource(R.string.plan), Modifier.padding(bottom = 4.dp), color = palette.muted, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
                }
            }
            MarkdownView(item.part.blocks)
        }
        is ChatItem.Remark -> Text(item.text, color = if (item.isError) palette.danger else palette.muted, fontSize = 14.sp, lineHeight = 20.sp)
        is ChatItem.Tool -> item.entry.tool?.let { ToolView(item.entry, it, actions) }
        is ChatItem.Asked -> CardView(actions.computer, actions.sessionKey, item.card)
        else -> Unit
    }
}

@Composable
private fun Around(item: ChatItem, isOnline: Boolean, actions: ItemActions, fork: ForkState) {
    when (item) {
        is ChatItem.Cut -> ShowAll(item.entry, actions)
        is ChatItem.Summary -> SummaryView(item.entry, actions, fork)
        is ChatItem.Outgoing -> OutgoingView(item.message, isOnline, actions)
        is ChatItem.Working -> WorkingView(item.since)
        is ChatItem.Preparing -> Text(stringResource(R.string.preparing_worktree), color = palette.muted, fontSize = 13.sp, lineHeight = 20.sp)
        else -> Unit
    }
}

@Composable
private fun Note(text: String, modifier: Modifier = Modifier) = Text(text, modifier, color = palette.muted, fontSize = 12.sp, lineHeight = 17.sp)

/** Below the last answer of a turn: what can be done with it, what it took and when it was given. */
@Composable
private fun SummaryView(entry: Entry, actions: ItemActions, fork: ForkState) {
    val now by produceState(System.currentTimeMillis()) {
        while (true) {
            delay(60_000)
            value = System.currentTimeMillis()
        }
    }
    val resources = LocalResources.current
    val parts = listOfNotNull(
        entry.took?.let { tookText((it + 500) / 1000) },
        entry.tokens?.let { tokensText(it) },
        entry.ended?.let { agoText(it, now, resources).ifEmpty { null } },
    )
    // The signs line up with the text above, not their larger touch areas.
    Row(Modifier.offset(x = (-14).dp), verticalAlignment = Alignment.CenterVertically) {
        SymbolButton(R.drawable.ic_copy, stringResource(R.string.copy_answer), isQuiet = true) { actions.useAnswer(entry, false) }
        SymbolButton(R.drawable.ic_send, stringResource(R.string.forward), isQuiet = true) { actions.useAnswer(entry, true) }
        if (fork != ForkState.Hidden) {
            SymbolButton(R.drawable.ic_fork, stringResource(R.string.fork_here), isQuiet = true, enabled = fork == ForkState.Enabled) { actions.fork(entry) }
        }
        Note(parts.joinToString(" · "))
    }
}

@Composable
private fun QuestionView(entry: Entry, actions: ItemActions) {
    val revert = LocalRevert.current
    val canQuote = LocalCanQuote.current
    val pictures = LocalPictures.current
    val forward = LocalForward.current
    val scope = rememberCoroutineScope()
    val copy = rememberCopy()
    val imageAction = rememberPictureAction()
    val haptics = LocalHapticFeedback.current
    var selected by remember { mutableStateOf<Int?>(null) }
    val open = { index: Int ->
        haptics.performHapticFeedback(HapticFeedbackType.LongPress)
        selected = index
    }
    val close = { selected = null }
    DisableSelection {
        val modifier = Modifier.combinedClickable(onLongClickLabel = stringResource(R.string.question_menu), onLongClick = { open(-1) }, onClick = {})
        Bubble(entry.text, entry.images, entry.id, modifier, open) {
            DropdownMenu(selected != null, close, containerColor = palette.surface) {
                if (entry.text.isNotBlank()) {
                    if (canQuote) MenuItem(R.string.quote, onClose = close) { actions.useFull(entry) { actions.quote(it.text) } }
                    MenuItem(R.string.copy, onClose = close) { actions.useFull(entry) { copy(it.text) } }
                    MenuItem(R.string.select_text, onClose = close) { scope.launch { actions.showAll(entry) } }
                }
                val image = entry.images.getOrNull(selected ?: -1) as? EntryImage.Here
                if (image != null && pictures != null) {
                    val picture = ViewedPicture(entry.id, image)
                    MenuItem(R.string.copy_image, onClose = close) { imageAction(pictures.source, picture, true) }
                    MenuItem(R.string.picture_save, onClose = close) { imageAction(pictures.source, picture, false) }
                }
                if (entry.images.all { it is EntryImage.Here }) MenuItem(R.string.forward, onClose = close) {
                    actions.useFull(entry) { full ->
                        val all = entry.images.filterIsInstance<EntryImage.Here>().map { ViewedPicture(entry.id, it) }
                        forward(Forward(full.text, pictures = all, source = pictures?.source))
                    }
                }
                if (entry.canRevert && revert != ForkState.Hidden) {
                    MenuItem(R.string.revert_here, isDangerous = true, enabled = revert == ForkState.Enabled, note = R.string.revert_not_now.takeIf { revert != ForkState.Enabled }, onClose = close) { actions.revert(entry) }
                }
            }
        }
    }
}

@Composable
private fun Bubble(
    text: String,
    images: List<EntryImage>,
    entry: String,
    modifier: Modifier = Modifier,
    onLongClick: ((Int) -> Unit)? = null,
    previews: List<String> = emptyList(),
    menu: @Composable () -> Unit = {},
) {
    BoxWithConstraints(Modifier.fillMaxWidth(), Alignment.CenterEnd) {
        menu()
        val most = maxWidth * 0.88f
        val shape = RoundedCornerShape(16.dp)
        Column(Modifier.widthIn(max = most).clip(shape).then(modifier).background(palette.bubble, shape)) {
            if (images.isNotEmpty()) DisableSelection { Box(Modifier.padding(3.dp)) { PictureTiles(entry, images, most - 6.dp, onLongClick, previews) } }
            if (text.isNotEmpty() || images.isEmpty()) Text(text, Modifier.padding(horizontal = 14.dp, vertical = 10.dp), style = MessageStyle)
        }
    }
}

@Composable
private fun ToolView(entry: Entry, tool: ToolDetail, actions: ItemActions) {
    var isOpen by rememberSaveable { mutableStateOf(false) }
    val shape = RoundedCornerShape(10.dp)
    val color = when (tool.state) {
        ToolState.Running -> palette.muted
        ToolState.Ok -> palette.ok
        ToolState.Failed -> palette.danger
    }
    val state = when (tool.state) {
        ToolState.Running -> R.string.tool_running
        ToolState.Ok -> R.string.tool_ok
        ToolState.Failed -> R.string.tool_failed
    }
    Column(Modifier.clip(shape).background(palette.card).border(1.dp, palette.border, shape)) {
        DisableSelection {
            Row(
                Modifier.fillMaxWidth().clickable(role = Role.Button) { isOpen = !isOpen }.heightIn(min = 48.dp).padding(horizontal = 12.dp, vertical = 8.dp),
                Arrangement.spacedBy(8.dp),
                Alignment.CenterVertically,
            ) {
                Icon(painterResource(if (isOpen) R.drawable.ic_unfolded else R.drawable.ic_folded), null, Modifier.size(16.dp), palette.muted)
                Text(
                    tool.title.ifEmpty { if (tool.format == ToolFormat.Thinking) stringResource(R.string.thinking) else "" },
                    Modifier.weight(1f),
                    style = CodeStyle,
                    maxLines = if (isOpen) Int.MAX_VALUE else 1,
                    overflow = TextOverflow.MiddleEllipsis.takeUnless { isOpen } ?: TextOverflow.Clip,
                )
                Text(tool.result.ifEmpty { stringResource(state) }, Modifier.widthIn(max = 140.dp), color = color, fontSize = 12.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
                val file = tool.file
                val open = LocalOpenFile.current
                if (file != null && open != null) SymbolButton(R.drawable.ic_file, stringResource(R.string.open_file), Modifier.size(40.dp), isQuiet = true) { open(FileLink(file, null)) }
            }
        }
        if (isOpen) {
            Column(Modifier.padding(start = 8.dp, end = 8.dp, bottom = 8.dp), Arrangement.spacedBy(4.dp)) {
                if (tool.format == ToolFormat.Diff && tool.detail.isNotEmpty()) {
                    DiffView(tool.detail)
                } else {
                    val title = stringResource(if (tool.format == ToolFormat.Thinking) R.string.thinking else R.string.output)
                    CodeView(tool.detail.ifEmpty { stringResource(R.string.no_output) }, title, canCopy = tool.detail.isNotEmpty())
                }
                if (tool.cut != null) DisableSelection { ShowAll(entry, actions) }
            }
        }
    }
}

/** Color is not the only sign: every line keeps its + or -. */
@Composable
fun DiffView(text: String) {
    var isWhole by rememberSaveable { mutableStateOf(false) }
    val colors = palette
    val lines = remember(text) { text.removeSuffix("\n").split('\n') }
    val shown = remember(lines, isWhole, colors) {
        buildAnnotatedString {
            (if (isWhole) lines else lines.take(DIFF_LINES)).forEachIndexed { index, line ->
                if (index > 0) append('\n')
                val color = when {
                    line.startsWith("@@") -> colors.accent
                    line.startsWith("+") -> colors.ok
                    line.startsWith("-") -> colors.danger
                    else -> colors.text
                }
                withStyle(SpanStyle(color)) { append(line) }
            }
        }
    }
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(palette.code)) {
        Text(shown, Modifier.horizontalScroll(rememberScrollState()).padding(12.dp), style = CodeStyle, softWrap = false)
        if (lines.size > DIFF_LINES) {
            DisableSelection {
                PlainButton(if (isWhole) stringResource(R.string.show_less) else stringResource(R.string.show_more, lines.size)) { isWhole = !isWhole }
            }
        }
    }
}

@Composable
private fun ShowAll(entry: Entry, actions: ItemActions) {
    val scope = rememberCoroutineScope()
    var isLoading by remember { mutableStateOf(false) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Note(stringResource(R.string.cut))
        PlainButton(stringResource(R.string.show_all), enabled = !isLoading) {
            isLoading = true
            scope.launch {
                actions.showAll(entry)
                isLoading = false
            }
        }
    }
}

/** A message of this device that the conversation does not show yet. */
@Composable
private fun OutgoingView(message: OutgoingMessage, isOnline: Boolean, actions: ItemActions) {
    val needsUser = message.state == SendState.Failed || message.state == SendState.Unsure
    val progress by actions.computer.state.watch(message.id) { state -> state.upload?.takeIf { it.message == message.id } }
    val sent = progress
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(4.dp), Alignment.End) {
        Bubble(message.text, message.images.map { it.picture }, message.id, previews = message.images.map { it.thumbnail })
        Text(
            when {
                sent == null -> describe(message, isOnline)
                message.images.size > 1 -> stringResource(R.string.album_upload, sent.image, message.images.size, (sent.fraction * 100).toInt())
                else -> stringResource(R.string.sending_images, (sent.progress * 100).toInt())
            },
            Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            color = if (needsUser) palette.danger else palette.muted,
            fontSize = 12.sp,
            lineHeight = 17.sp,
        )
        if (needsUser) {
            Row {
                PlainButton(stringResource(R.string.resend)) { actions.retry(message.id) }
                PlainButton(stringResource(R.string.delete)) { actions.discard(message.id) }
            }
        } else if (message.state == SendState.Waiting && message.images.isNotEmpty()) {
            PlainButton(stringResource(R.string.cancel)) { actions.discard(message.id) }
        }
    }
}

/** Says that the agent is busy, also while it has nothing new to show. */
@Composable
private fun WorkingView(since: Long?) {
    val now by produceState(System.currentTimeMillis()) {
        while (true) {
            delay(1000)
            value = System.currentTimeMillis()
        }
    }
    // The computer's clock may be ahead of this one.
    val seconds = if (since == null) 0 else (now - since) / 1000
    val working = stringResource(R.string.working)
    Text(if (seconds > 0) "$working · ${tookText(seconds)}" else working, color = palette.muted, fontSize = 13.sp, lineHeight = 20.sp)
}

/** An entry in full, above everything else. */
@Composable
fun WholeText(entry: Entry, onClose: () -> Unit) {
    val text = entry.tool?.detail?.ifEmpty { null } ?: entry.text
    WholeText(text, entry.tool?.title?.ifEmpty { null } ?: stringResource(R.string.show_all), onClose)
}

@Composable
fun WholeText(text: String, title: String, onClose: () -> Unit) {
    val chunks = remember(text) { splitIntoChunks(text) }
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Surface(Modifier.fillMaxSize(), color = palette.background, contentColor = palette.text) {
            Column(Modifier.safeDrawingPadding()) {
                Row(Modifier.padding(start = 16.dp, end = 4.dp, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                    Text(title, Modifier.weight(1f).semantics { heading() }, fontSize = 17.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                    PlainButton(stringResource(R.string.close), onClick = onClose)
                }
                HorizontalDivider(color = palette.border)
                SelectionContainer {
                    LazyColumn(contentPadding = PaddingValues(16.dp)) { items(chunks) { Text(it, style = CodeStyle) } }
                }
            }
        }
    }
}
