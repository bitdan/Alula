package io.github.bitdan.alula.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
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
import io.github.bitdan.alula.protocol.Card
import io.github.bitdan.alula.protocol.CardContent
import io.github.bitdan.alula.protocol.Entry
import io.github.bitdan.alula.protocol.ToolDetail
import io.github.bitdan.alula.protocol.ToolFormat
import io.github.bitdan.alula.protocol.ToolState
import io.github.bitdan.alula.sync.OutgoingMessage
import io.github.bitdan.alula.sync.SendState
import io.github.bitdan.alula.sync.splitIntoChunks
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

class ItemActions(val showAll: suspend (Entry) -> Unit, val retry: (String) -> Unit, val discard: (String) -> Unit)

/** A longer diff starts folded. */
private const val DIFF_LINES = 16

@Composable
fun ItemView(item: ChatItem, isOnline: Boolean, actions: ItemActions) {
    when (item) {
        is ChatItem.Question -> Bubble(item.text)
        is ChatItem.Answer -> Column {
            if (item.isPlan && item.part.index == 0) {
                Text(stringResource(R.string.plan), Modifier.padding(bottom = 4.dp), color = palette.muted, fontSize = 13.sp, fontWeight = FontWeight.SemiBold)
            }
            MarkdownView(item.part.blocks)
        }
        is ChatItem.Remark -> Text(item.text, color = if (item.isError) palette.danger else palette.muted, fontSize = 14.sp, lineHeight = 20.sp)
        is ChatItem.Tool -> item.entry.tool?.let { ToolView(item.entry, it, actions) }
        is ChatItem.Cut -> ShowAll(item.entry, actions)
        is ChatItem.Summary -> Small(listOfNotNull(item.took?.let { tookText((it + 500) / 1000) }, item.tokens?.let { tokensText(it) }).joinToString(" · "))
        is ChatItem.Outgoing -> OutgoingView(item.message, isOnline, actions)
        is ChatItem.Asked -> CardView(item.card)
        is ChatItem.Working -> WorkingView(item.since)
        is ChatItem.Preparing -> Text(stringResource(R.string.preparing_worktree), color = palette.muted, fontSize = 13.sp, lineHeight = 20.sp)
    }
}

@Composable
private fun Small(text: String, modifier: Modifier = Modifier) = Text(text, modifier, color = palette.muted, fontSize = 12.sp, lineHeight = 17.sp)

@Composable
private fun Bubble(text: String) {
    BoxWithConstraints(Modifier.fillMaxWidth(), Alignment.CenterEnd) {
        Text(
            text,
            Modifier.widthIn(max = maxWidth * 0.88f).background(palette.bubble, RoundedCornerShape(16.dp)).padding(horizontal = 14.dp, vertical = 10.dp),
            style = MessageStyle,
        )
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
        }
        if (isOpen) {
            Column(Modifier.padding(start = 8.dp, end = 8.dp, bottom = 8.dp), Arrangement.spacedBy(4.dp)) {
                if (tool.format == ToolFormat.Diff && tool.detail.isNotEmpty()) {
                    DiffView(tool.detail)
                } else {
                    val title = stringResource(if (tool.format == ToolFormat.Thinking) R.string.thinking else R.string.output)
                    CodeView(tool.detail.ifEmpty { stringResource(R.string.no_output) }, title, canCopy = tool.detail.isNotEmpty())
                }
                if (tool.cut != null) ShowAll(entry, actions)
            }
        }
    }
}

/** Color is not the only sign: every line keeps its + or -. */
@Composable
private fun DiffView(text: String) {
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
            PlainButton(if (isWhole) stringResource(R.string.show_less) else stringResource(R.string.show_more, lines.size)) { isWhole = !isWhole }
        }
    }
}

@Composable
private fun ShowAll(entry: Entry, actions: ItemActions) {
    val scope = rememberCoroutineScope()
    var isLoading by remember { mutableStateOf(false) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Small(stringResource(R.string.cut))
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
    Column(Modifier.fillMaxWidth(), Arrangement.spacedBy(4.dp), Alignment.End) {
        Bubble(message.text)
        Text(
            describe(message, isOnline),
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
        }
    }
}

/** Only says what is asked. Answering from here comes later, so nothing may look like a button. */
@Composable
private fun CardView(card: Card) {
    val shape = RoundedCornerShape(12.dp)
    Column(Modifier.fillMaxWidth().background(palette.card, shape).border(1.dp, palette.accent, shape).padding(14.dp), Arrangement.spacedBy(6.dp)) {
        Text(stringResource(titleOf(card.content)), fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
        when (val content = card.content) {
            is CardContent.Command -> CardCode(content.command)
            is CardContent.Files -> CardCode(content.files.joinToString("\n") { it.path })
            is CardContent.Permissions -> CardText(content.reason)
            is CardContent.Tool -> CardCode(content.name)
            is CardContent.Delegation -> CardText(content.title)
            is CardContent.Plan -> Unit
            is CardContent.Questions -> content.questions.forEach { CardText(it.question) }
            is CardContent.Computer -> CardText(content.text)
        }
        Text(stringResource(R.string.on_computer), color = palette.warning, fontSize = 13.sp, lineHeight = 18.sp)
    }
}

@Composable
private fun CardText(text: String) {
    if (text.isNotEmpty()) Text(text, fontSize = 14.sp, lineHeight = 20.sp)
}

@Composable
private fun CardCode(text: String) = Text(text, style = CodeStyle, maxLines = 6, overflow = TextOverflow.Ellipsis)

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
    val chunks = remember(text) { splitIntoChunks(text) }
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Surface(Modifier.fillMaxSize(), color = palette.background, contentColor = palette.text) {
            Column(Modifier.safeDrawingPadding()) {
                Row(Modifier.padding(start = 16.dp, end = 4.dp, top = 4.dp, bottom = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                    val title = entry.tool?.title?.ifEmpty { null } ?: stringResource(R.string.show_all)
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
