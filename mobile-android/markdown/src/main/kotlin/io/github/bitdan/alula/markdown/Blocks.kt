package io.github.bitdan.alula.markdown

// The Markdown that agents write: CommonMark with tables, task lists, strikethrough and bare links.
// Left out: HTML, footnotes and links defined elsewhere, which are shown as they are typed. A line
// break inside a paragraph stays one, because that is how a chat is read.

public sealed interface Block {
    public data class Paragraph(val text: List<Span>) : Block

    public data class Heading(val level: Int, val text: List<Span>) : Block

    public data class Code(val language: String, val text: String) : Block

    public data class Quote(val blocks: List<Block>) : Block

    /** [start] is the number of the first item, null for bullets. */
    public data class Items(val start: Int?, val items: List<Item>) : Block

    /** The first row is the head. Every row has the same number of cells. */
    public data class Table(val rows: List<List<List<Span>>>) : Block

    public data object Rule : Block
}

/** [isDone] is null unless the item is a task. */
public data class Item(val isDone: Boolean?, val blocks: List<Block>)

/** Text that looks the same from its beginning to its end. */
public data class Span(
    val text: String,
    val isBold: Boolean = false,
    val isItalic: Boolean = false,
    val isStruck: Boolean = false,
    val isCode: Boolean = false,
    val link: String? = null,
)

public fun parseMarkdown(source: String): List<Block> = parseBlocks(source.lines(), 0)

/** Deeper than this, marks are plain text. */
private const val MAX_DEPTH = 16

private class Marker(val number: Int?, val indent: Int, val contentIndent: Int, val isEmpty: Boolean)

private fun parseBlocks(lines: List<String>, depth: Int): List<Block> {
    val blocks = mutableListOf<Block>()
    var at = 0
    while (at < lines.size) {
        val line = lines[at]
        val fence = fenceOf(line)
        when {
            line.isBlank() -> at += 1
            fence != null -> {
                val end = (at + 1 until lines.size).find { closes(lines[it], fence) } ?: lines.size
                val indent = indentOf(line)
                val text = lines.subList(at + 1, end).joinToString("\n") { withoutIndent(it, indent) }
                blocks += Block.Code(line.trim().drop(fence.length).trim().substringBefore(' '), text)
                at = end + 1
            }
            headingLevel(line) > 0 -> {
                val text = line.trim().drop(headingLevel(line)).trim()
                val withoutEnd = text.trimEnd('#')
                val isClosed = withoutEnd.isEmpty() || withoutEnd.last().isWhitespace()
                blocks += Block.Heading(headingLevel(line), parseSpans(if (isClosed) withoutEnd.trim() else text))
                at += 1
            }
            isRule(line) -> {
                blocks += Block.Rule
                at += 1
            }
            isQuote(line) && depth < MAX_DEPTH -> {
                val end = endOf(lines, at) { index -> isQuote(lines[index]) || isLazy(lines, index) }
                val inside = lines.subList(at, end).map { if (isQuote(it)) it.trimStart().drop(1).removePrefix(" ") else it }
                blocks += Block.Quote(parseBlocks(inside, depth + 1))
                at = end
            }
            markerOf(line) != null && depth < MAX_DEPTH -> {
                val items = mutableListOf<Item>()
                val first = checkNotNull(markerOf(line))
                var marker: Marker? = first
                while (marker != null) {
                    val end = endOfItem(lines, at, marker)
                    items += parseItem(lines.subList(at, end), marker, depth)
                    at = end
                    marker = lines.getOrNull(at)?.let(::markerOf)?.takeIf { (it.number == null) == (first.number == null) && !isRule(lines[at]) }
                }
                blocks += Block.Items(first.number, items)
            }
            isTable(lines, at) -> {
                val columns = cellsOf(line).size
                val end = endOf(lines, at + 2) { !lines[it].isBlank() && !startsBlock(lines, it) }
                val rows = (listOf(line) + lines.subList(at + 2, end)).map { row ->
                    val cells = cellsOf(row)
                    List(columns) { parseSpans(cells.getOrElse(it) { "" }) }
                }
                blocks += Block.Table(rows)
                at = end
            }
            indentOf(line) >= 4 -> {
                val end = endOf(lines, at) { lines[it].isBlank() || indentOf(lines[it]) >= 4 }
                blocks += Block.Code("", lines.subList(at, end).joinToString("\n") { withoutIndent(it, 4) }.trimEnd())
                at = end
            }
            else -> {
                var end = at + 1
                while (end < lines.size && !lines[end].isBlank() && underlineLevel(lines[end]) == 0 && !startsBlock(lines, end)) end += 1
                val text = parseSpans(lines.subList(at, end).joinToString("\n") { it.trim().removeSuffix("\\") })
                val level = lines.getOrNull(end)?.let(::underlineLevel) ?: 0
                blocks += if (level > 0) Block.Heading(level, text) else Block.Paragraph(text)
                at = if (level > 0) end + 1 else end
            }
        }
    }
    return blocks
}

private inline fun endOf(lines: List<String>, from: Int, belongs: (Int) -> Boolean): Int {
    var end = minOf(from, lines.size)
    while (end < lines.size && belongs(end)) end += 1
    return end
}

private fun parseItem(lines: List<String>, marker: Marker, depth: Int): Item {
    val first = lines.first().drop(marker.contentIndent)
    val isDone = when {
        first.startsWith("[ ] ") -> false
        first.startsWith("[x] ") || first.startsWith("[X] ") -> true
        else -> null
    }
    val rest = lines.drop(1).map { withoutIndent(it, marker.contentIndent) }
    return Item(isDone, parseBlocks(listOf(if (isDone == null) first else first.drop(4)) + rest, depth + 1))
}

/** Lines that are indented as far as its text belong to an item, also after an empty line. */
private fun endOfItem(lines: List<String>, start: Int, marker: Marker): Int {
    var end = start + 1
    while (end < lines.size) {
        if (lines[end].isBlank()) {
            val next = (end until lines.size).find { !lines[it].isBlank() } ?: return end
            if (indentOf(lines[next]) < marker.contentIndent) return if (markerOf(lines[next]) != null) next else end
            end = next
        } else if (indentOf(lines[end]) < marker.contentIndent && (markerOf(lines[end]) != null || !isLazy(lines, end))) {
            return end
        }
        end += 1
    }
    return end
}

/** Goes on with the paragraph of the line above, although a mark or an indent is missing. */
private fun isLazy(lines: List<String>, index: Int): Boolean =
    !lines[index].isBlank() && !lines[index - 1].isBlank() && !startsBlock(lines, index) && fenceOf(lines[index - 1]) == null

/** Whether a line ends the paragraph above it. */
private fun startsBlock(lines: List<String>, index: Int): Boolean {
    val line = lines[index]
    // Otherwise a line that happens to begin with a year would start a list.
    val marker = markerOf(line)?.takeIf { !it.isEmpty && (it.number ?: 1) == 1 }
    return marker != null || fenceOf(line) != null || headingLevel(line) > 0 || isRule(line) || isQuote(line) || isTable(lines, index)
}

private fun indentOf(line: String): Int {
    var indent = 0
    for (character in line) {
        when (character) {
            ' ' -> indent += 1
            '\t' -> indent += 4 - indent % 4
            else -> return indent
        }
    }
    return indent
}

/** Takes away up to [indent] columns of space. */
private fun withoutIndent(line: String, indent: Int): String {
    var column = 0
    var index = 0
    while (index < line.length && column < indent) {
        when (line[index]) {
            ' ' -> column += 1
            '\t' -> column += 4 - column % 4
            else -> break
        }
        index += 1
    }
    return " ".repeat(maxOf(0, column - indent)) + line.substring(index)
}

/** The marks that open a block of code, or null. */
internal fun fenceOf(line: String): String? {
    if (indentOf(line) > 3) return null
    val text = line.trimStart()
    val mark = text.firstOrNull()?.takeIf { it == '`' || it == '~' } ?: return null
    val fence = text.takeWhile { it == mark }
    return fence.takeIf { it.length >= 3 && (mark == '~' || '`' !in text.drop(it.length)) }
}

internal fun closes(line: String, fence: String): Boolean {
    val text = line.trim()
    return indentOf(line) <= 3 && text.length >= fence.length && text.all { it == fence[0] }
}

private fun headingLevel(line: String): Int {
    if (indentOf(line) > 3) return 0
    val text = line.trimStart()
    val level = text.takeWhile { it == '#' }.length
    return if (level in 1..6 && (text.length == level || text[level].isWhitespace())) level else 0
}

/** A line of `===` or `---` makes a heading of the paragraph above it. Fewer marks may be an item that is still being written. */
private fun underlineLevel(line: String): Int {
    val text = line.trim()
    return when {
        indentOf(line) > 3 || text.length < 3 -> 0
        text.all { it == '=' } -> 1
        text.all { it == '-' } -> 2
        else -> 0
    }
}

private fun isRule(line: String): Boolean {
    if (indentOf(line) > 3) return false
    val marks = line.filterNot { it.isWhitespace() }
    return marks.length >= 3 && marks[0] in "-*_" && marks.all { it == marks[0] }
}

private fun isQuote(line: String): Boolean = indentOf(line) <= 3 && line.trimStart().startsWith(">")

private fun markerOf(line: String): Marker? {
    val indent = indentOf(line)
    val text = line.trimStart()
    val digits = text.takeWhile { it in '0'..'9' }
    val length = when {
        text.isEmpty() -> return null
        digits.isEmpty() -> if (text[0] in "-*+") 1 else return null
        digits.length <= 9 && text.length > digits.length && text[digits.length] in ".)" -> digits.length + 1
        else -> return null
    }
    val rest = text.substring(length)
    if (rest.isNotEmpty() && !rest[0].isWhitespace() || indent > 3) return null
    val spaces = indentOf(rest)
    // More than four spaces after the mark are the indent of code inside the item.
    val gap = if (rest.isBlank() || spaces > 4) 1 else spaces
    return Marker(digits.toIntOrNull(), indent, indent + length + gap, rest.isBlank())
}

private fun isTable(lines: List<String>, index: Int): Boolean {
    val separator = lines.getOrNull(index + 1) ?: return false
    if ('|' !in lines[index] || '-' !in separator || separator.any { it !in "|-: \t" }) return false
    val cells = cellsOf(separator)
    return cells.size == cellsOf(lines[index]).size && cells.all { cell -> cell.removePrefix(":").removeSuffix(":").let { it.isNotEmpty() && it.all { mark -> mark == '-' } } }
}

private fun cellsOf(row: String): List<String> {
    val text = row.trim().removePrefix("|")
    val cells = mutableListOf(StringBuilder())
    var index = 0
    while (index < text.length) {
        val character = text[index]
        if (character == '\\' && text.getOrNull(index + 1) == '|') {
            cells.last().append('|')
            index += 1
        } else if (character == '|') {
            cells += StringBuilder()
        } else {
            cells.last().append(character)
        }
        index += 1
    }
    if (cells.size > 1 && cells.last().isBlank()) cells.removeAt(cells.size - 1)
    return cells.map { it.toString().trim() }
}

/** What copying a whole message gives: readable text, code included, without the marks. */
public fun plainText(blocks: List<Block>): String = plainText(blocks, 0, "\n\n")

private fun plainText(blocks: List<Block>, depth: Int, between: String): String = blocks.joinToString(between) { block ->
    when (block) {
        is Block.Paragraph -> plain(block.text)
        is Block.Heading -> plain(block.text)
        is Block.Code -> block.text
        is Block.Quote -> plainText(block.blocks, depth, "\n")
        is Block.Items -> block.items.withIndex().joinToString("\n") { (index, item) ->
            "    ".repeat(depth) + markOf(block, index, depth) + " " + plainText(item.blocks, depth + 1, "\n")
        }
        is Block.Table -> block.rows.joinToString("\n") { row -> row.joinToString("  │  ", transform = ::plain) }
        Block.Rule -> "———"
    }
}

/** What stands in front of an item. */
public fun markOf(items: Block.Items, index: Int, depth: Int): String = when (items.items[index].isDone) {
    true -> "☑"
    false -> "☐"
    null -> items.start?.let { "${it + index}." } ?: if (depth > 0) "◦" else "•"
}

private fun plain(spans: List<Span>): String = spans.joinToString("") { it.text }
