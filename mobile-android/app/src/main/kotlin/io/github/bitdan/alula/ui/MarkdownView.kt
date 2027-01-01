package io.github.bitdan.alula.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.selection.DisableSelection
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.drawBehind
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Constraints
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.em
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.markdown.Block
import io.github.bitdan.alula.markdown.Item
import io.github.bitdan.alula.markdown.Span
import io.github.bitdan.alula.markdown.markOf
import io.github.bitdan.alula.sync.FileLink
import io.github.bitdan.alula.sync.fileInCode
import io.github.bitdan.alula.sync.fileLink

val MessageStyle = TextStyle(fontSize = 16.sp, lineHeight = 25.sp)
val CodeStyle = TextStyle(fontSize = 13.sp, lineHeight = 20.sp, fontFamily = FontFamily.Monospace)

@Composable
fun MarkdownView(blocks: List<Block>, depth: Int = 0) {
    Column(verticalArrangement = Arrangement.spacedBy(if (depth == 0) 12.dp else 4.dp)) {
        for (block in blocks) BlockView(block, depth)
    }
}

@Composable
private fun BlockView(block: Block, depth: Int) {
    when (block) {
        is Block.Paragraph -> SpansView(block.text, MessageStyle)
        is Block.Heading -> {
            val size = when (block.level) {
                1 -> 22.sp
                2 -> 19.sp
                else -> 17.sp
            }
            val style = TextStyle(fontSize = size, lineHeight = 1.4.em, fontWeight = FontWeight.SemiBold)
            SpansView(block.text, style, Modifier.padding(top = 4.dp).semantics { heading() })
        }
        is Block.Code -> CodeView(block.text, block.language)
        is Block.Quote -> {
            val line = palette.border
            Box(
                Modifier
                    .drawBehind { drawRect(line, size = Size(3.dp.toPx(), size.height)) }
                    .padding(start = 12.dp),
            ) { MarkdownView(block.blocks, depth + 1) }
        }
        is Block.Items -> Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
            block.items.forEachIndexed { index, item -> ItemView(markOf(block, index, depth), item, depth) }
        }
        is Block.Table -> TableView(block)
        Block.Rule -> HorizontalDivider(Modifier.padding(vertical = 4.dp), color = palette.border)
    }
}

@Composable
private fun ItemView(mark: String, item: Item, depth: Int) {
    // Reading the nested baseline during LazyColumn prefetch can place detached text nodes (#155).
    Row(verticalAlignment = Alignment.Top) {
        DisableSelection { Text(mark, Modifier.widthIn(min = 20.dp).padding(end = 6.dp), color = palette.muted, style = MessageStyle) }
        Box(Modifier.weight(1f)) { MarkdownView(item.blocks, depth + 1) }
    }
}

@Composable
private fun SpansView(spans: List<Span>, style: TextStyle, modifier: Modifier = Modifier) {
    val colors = palette
    val open = LocalOpenFile.current
    val text = remember(spans, colors, open) { styled(spans, colors, open) }
    Text(text, modifier, color = colors.text, style = style)
}

private fun styled(spans: List<Span>, colors: Palette, open: ((FileLink) -> Unit)?): AnnotatedString = buildAnnotatedString {
    for (span in spans) {
        val style = SpanStyle(
            fontWeight = if (span.isBold) FontWeight.SemiBold else null,
            fontStyle = if (span.isItalic) FontStyle.Italic else null,
            textDecoration = if (span.isStruck) TextDecoration.LineThrough else null,
            fontFamily = if (span.isCode) FontFamily.Monospace else null,
            fontSize = if (span.isCode) 0.9.em else SpanStyle().fontSize,
            background = if (span.isCode) colors.code else SpanStyle().background,
        )
        val link = span.link
        // Agents also link to files of the project, or only name them.
        val file = if (open == null) null else if (link != null) fileLink(link) else if (span.isCode) fileInCode(span.text) else null
        val underlined = style.copy(color = colors.accent, textDecoration = TextDecoration.Underline)
        if (link != null && (link.startsWith("https://") || link.startsWith("http://"))) {
            withLink(LinkAnnotation.Url(link, TextLinkStyles(underlined))) { append(span.text) }
        } else if (file != null) {
            withLink(LinkAnnotation.Clickable(file.path, TextLinkStyles(underlined)) { open?.invoke(file) }) { append(span.text) }
        } else {
            withStyle(style) { append(span.text) }
        }
    }
}

/** Long lines are not wrapped: code is read by its shape. */
@Composable
fun CodeView(text: String, title: String, canCopy: Boolean = true) {
    val copy = rememberCopy()
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(palette.code)) {
        DisableSelection {
            Row(Modifier.padding(start = 12.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(title, Modifier.weight(1f), color = palette.muted, fontSize = 12.sp, maxLines = 1)
                if (canCopy) SymbolButton(R.drawable.ic_copy, stringResource(R.string.copy)) { copy(text) }
            }
        }
        Text(
            text,
            Modifier.horizontalScroll(rememberScrollState()).padding(start = 12.dp, end = 12.dp, bottom = 12.dp, top = if (canCopy) 0.dp else 6.dp),
            color = palette.text,
            style = CodeStyle,
            softWrap = false,
        )
    }
}

/** As wide as its content needs, and scrolled sideways when that is wider than the screen. */
@Composable
private fun TableView(table: Block.Table) {
    val columns = table.rows.first().size
    val line = palette.border
    Layout(
        content = {
            table.rows.forEachIndexed { index, row ->
                val style = MessageStyle.copy(fontSize = 14.sp, lineHeight = 21.sp, fontWeight = if (index == 0) FontWeight.SemiBold else null)
                for (cell in row) SpansView(cell, style, Modifier.padding(horizontal = 10.dp, vertical = 6.dp))
            }
            repeat(table.rows.size - 1) { Box(Modifier.background(line)) }
        },
        modifier = Modifier.horizontalScroll(rememberScrollState()),
    ) { measurables, _ ->
        val (cells, lines) = measurables.withIndex().partition { it.index < columns * table.rows.size }
        val placeables = cells.map { it.value.measure(Constraints(maxWidth = 260.dp.roundToPx())) }
        val widths = List(columns) { column -> placeables.filterIndexed { index, _ -> index % columns == column }.maxOf { it.width } }
        val rows = placeables.chunked(columns)
        val heights = rows.map { row -> row.maxOf { it.height } }
        val placedLines = lines.map { it.value.measure(Constraints.fixed(widths.sum(), 1.dp.roundToPx())) }
        layout(widths.sum(), heights.sum()) {
            var y = 0
            rows.forEachIndexed { index, row ->
                var x = 0
                row.forEachIndexed { column, cell ->
                    cell.place(x, y)
                    x += widths[column]
                }
                y += heights[index]
                placedLines.getOrNull(index)?.place(0, y)
            }
        }
    }
}
