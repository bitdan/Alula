package io.github.bitdan.alula.markdown

/** A piece of a text that can be shown on its own. [index] counts from the beginning of the text. */
public class Part internal constructor(public val index: Int, public val blocks: List<Block>)

/**
 * Reads Markdown that is still being written. Everything up to the last empty line between two blocks is
 * read once and never again, so an update costs the same however long the text gets. Reading all parts
 * gives the same as reading the text in one piece.
 */
public class StreamingMarkdown {
    private var text = ""
    private var closed = mutableListOf<Part>()

    /** Where the open part starts. */
    private var start = 0

    /** Up to here the lines were looked at. Always the start of a line. */
    private var scanned = 0
    private var fence: String? = null

    /** The finished parts are the same objects as the last time. */
    public fun update(text: String): List<Part> {
        if (!text.startsWith(this.text)) reset()
        this.text = text
        closeParts()
        val open = text.substring(start)
        return if (open.isBlank()) closed.toList() else closed + Part(closed.size, parseMarkdown(open))
    }

    private fun closeParts() {
        while (true) {
            val end = text.indexOf('\n', scanned)
            if (end < 0) return
            val line = text.substring(scanned, end)
            val open = fence
            if (open != null) {
                if (closes(line, open)) fence = null
            } else if (line.isBlank()) {
                when (nextLineStartsBlock(end + 1)) {
                    null -> return
                    true -> close(end + 1)
                    false -> Unit
                }
            } else {
                fence = fenceOf(line)
            }
            scanned = end + 1
        }
    }

    private fun close(end: Int) {
        val part = text.substring(start, end)
        if (part.isNotBlank()) closed += Part(closed.size, parseMarkdown(part))
        start = end
    }

    /**
     * An indented line or another item may still belong to the list above. Null while that cannot be told:
     * the line has only just begun.
     */
    private fun nextLineStartsBlock(index: Int): Boolean? {
        val first = text.getOrNull(index) ?: return null
        if (first.isWhitespace()) return false
        if (first !in "-*+" && first !in '0'..'9') return true
        val end = text.indexOf('\n', index).let { if (it < 0) text.length else it }
        // The longest mark is nine digits, a dot and a space.
        if (end == text.length && end - index < 11) return null
        val mark = text.substring(index, end).dropWhile { it in '0'..'9' }
        val hasNumber = first in '0'..'9'
        val isItem = mark.isNotEmpty() && mark[0] in (if (hasNumber) ".)" else "-*+") && (mark.length == 1 || mark[1].isWhitespace())
        return !isItem
    }

    /** The text was replaced instead of continued. */
    private fun reset() {
        closed = mutableListOf()
        start = 0
        scanned = 0
        fence = null
    }
}
