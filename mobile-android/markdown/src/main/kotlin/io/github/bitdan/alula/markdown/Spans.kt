package io.github.bitdan.alula.markdown

/** What one parse needs to know about the whole text, found out once so that no input takes forever. */
private class Source(val text: String) {
    /** The bracket that closes the one at an index, or -1. Brackets in code do not count. */
    val closing = IntArray(text.length) { -1 }

    /** Where runs of a number of backticks start. */
    private val ticks = HashMap<Int, MutableList<Int>>()

    init {
        var index = 0
        while (index < text.length) {
            val length = runLength(index, '`')
            if (length > 0) ticks.getOrPut(length) { mutableListOf() } += index
            index += maxOf(1, length)
        }
        val open = ArrayDeque<Int>()
        index = 0
        while (index < text.length) {
            when (text[index]) {
                '\\' -> index += 1
                '`' -> index = maxOf(index, endOfCode(index) - 1)
                '[' -> open.addLast(index)
                ']' -> open.removeLastOrNull()?.let { closing[it] = index }
            }
            index += 1
        }
    }

    fun runLength(index: Int, mark: Char): Int {
        var end = index
        while (end < text.length && text[end] == mark) end += 1
        return end - index
    }

    /** Behind the code that starts here. Behind the backticks alone when nothing closes them. */
    fun endOfCode(index: Int): Int {
        val length = runLength(index, '`')
        val starts = ticks[length].orEmpty()
        val found = starts.binarySearch(index + length).let { if (it < 0) -it - 1 else it }
        return if (found < starts.size) starts[found] + length else index + length
    }
}

private class Piece(var text: String, var style: Span) {
    /** For a run of `*`, `_` or `~` that may still turn out to be a mark. */
    var mark: Char? = null
    var canOpen = false
    var canClose = false
}

/** How far back a closing mark looks for the one that opens it. */
private const val MAX_OPEN_MARKS = 50

internal fun parseSpans(text: String): List<Span> {
    val spans = mutableListOf<Span>()
    for (piece in parsePieces(text, null, 0)) {
        if (piece.text.isEmpty()) continue
        val last = spans.lastOrNull()
        if (last != null && last.copy(text = "") == piece.style) spans[spans.size - 1] = last.copy(text = last.text + piece.text)
        else spans += piece.style.copy(text = piece.text)
    }
    return spans
}

private fun parsePieces(text: String, link: String?, depth: Int): List<Piece> {
    val source = Source(text)
    val style = Span("", link = link)
    val pieces = mutableListOf<Piece>()
    val plain = StringBuilder()
    fun endPlain() {
        if (plain.isNotEmpty()) pieces += Piece(plain.toString(), style)
        plain.clear()
    }

    var index = 0
    while (index < text.length) {
        val character = text[index]
        when {
            character == '\\' && text.getOrNull(index + 1)?.let(::isAsciiPunctuation) == true -> {
                plain.append(text[index + 1])
                index += 2
            }
            character == '`' -> {
                val length = source.runLength(index, '`')
                val end = source.endOfCode(index)
                if (end == index + length) {
                    plain.append(text, index, end)
                } else {
                    endPlain()
                    pieces += Piece(trimCode(text.substring(index + length, end - length)), style.copy(isCode = true))
                }
                index = end
            }
            character == '[' || character == '!' && text.getOrNull(index + 1) == '[' -> {
                val open = if (character == '[') index else index + 1
                val target = if (link == null && depth == 0) targetAfter(text, source.closing[open]) else null
                if (target == null) {
                    plain.append(character)
                    index += 1
                } else {
                    endPlain()
                    val label = text.substring(open + 1, source.closing[open])
                    pieces += parsePieces(label.ifBlank { target.url }, target.url, depth + 1)
                    index = target.end
                }
            }
            character == '<' && link == null && urlEnd(text, index + 1).let { it > index + 1 && text.getOrNull(it) == '>' } -> {
                endPlain()
                val end = urlEnd(text, index + 1)
                pieces += text.substring(index + 1, end).let { Piece(it, style.copy(link = it)) }
                index = end + 1
            }
            character == '<' && lineBreak(text, index) > 0 -> {
                plain.append('\n')
                index += lineBreak(text, index)
            }
            character == 'h' && link == null && text.getOrNull(index - 1)?.let { it.code < 128 && it.isLetterOrDigit() } != true && urlEnd(text, index) > index -> {
                endPlain()
                val url = trimUrl(text.substring(index, urlEnd(text, index)))
                pieces += Piece(url, style.copy(link = url))
                index += url.length
            }
            character == '&' -> {
                val entity = entityAt(text, index)
                plain.append(entity?.first ?: "&")
                index += entity?.second ?: 1
            }
            character == '*' || character == '_' || character == '~' -> {
                val length = source.runLength(index, character)
                if (character == '~' && length != 2) {
                    plain.append(text, index, index + length)
                } else {
                    endPlain()
                    pieces += markAt(text, index, length, style)
                }
                index += length
            }
            else -> {
                plain.append(character)
                index += 1
            }
        }
    }
    endPlain()
    pairMarks(pieces)
    return pieces
}

/** Decides by its neighbors whether a run of marks may open or close something. */
private fun markAt(text: String, index: Int, length: Int, style: Span): Piece {
    val before = kindOf(text.getOrNull(index - 1))
    val after = kindOf(text.getOrNull(index + length))
    // CommonMark wants a space where a mark touches punctuation on its inside. Chinese has none, and
    // would lose the bold in **“重点”**是, so its characters count as well.
    val opens = after != Kind.Space && (after != Kind.Punctuation || before != Kind.Letter)
    val closes = before != Kind.Space && (before != Kind.Punctuation || after != Kind.Letter)
    return Piece(text.substring(index, index + length), style).apply {
        mark = text[index]
        val isInWord = mark == '_' && opens && closes
        canOpen = opens && (!isInWord || before == Kind.Punctuation)
        canClose = closes && (!isInWord || after == Kind.Punctuation)
    }
}

private fun pairMarks(pieces: List<Piece>) {
    val open = mutableListOf<Int>()
    for (index in pieces.indices) {
        val closer = pieces[index]
        val mark = closer.mark ?: continue
        while (closer.canClose && closer.text.isNotEmpty()) {
            val found = (open.indices.reversed()).asSequence().take(MAX_OPEN_MARKS).find { candidate ->
                val opener = pieces[open[candidate]]
                val isEither = opener.canClose || closer.canOpen
                val sum = opener.text.length + closer.text.length
                // Keeps *a**b* from being taken apart in the wrong place.
                opener.mark == mark && !(isEither && sum % 3 == 0 && (opener.text.length % 3 != 0 || closer.text.length % 3 != 0))
            } ?: break
            val opener = pieces[open[found]]
            val length = if (minOf(opener.text.length, closer.text.length) >= 2) 2 else 1
            for (inside in open[found] + 1 until index) {
                val style = pieces[inside].style
                pieces[inside].style = when {
                    mark == '~' -> style.copy(isStruck = true)
                    length == 2 -> style.copy(isBold = true)
                    else -> style.copy(isItalic = true)
                }
            }
            opener.text = opener.text.drop(length)
            closer.text = closer.text.drop(length)
            open.subList(if (opener.text.isEmpty()) found else found + 1, open.size).clear()
        }
        if (closer.canOpen && closer.text.isNotEmpty()) open += index
    }
}

private class Target(val url: String, val end: Int)

private const val MAX_URL = 2000

/** Reads `(url "title")` behind the bracket at [bracket]. */
private fun targetAfter(text: String, bracket: Int): Target? {
    if (bracket < 0 || text.getOrNull(bracket + 1) != '(') return null
    var index = bracket + 2
    while (text.getOrNull(index) == ' ') index += 1
    val url = StringBuilder()
    if (text.getOrNull(index) == '<') {
        index += 1
        while (index < text.length && text[index] != '>' && text[index] != '\n' && url.length < MAX_URL) url.append(text[index++])
        if (text.getOrNull(index) != '>') return null
        index += 1
    } else {
        var depth = 0
        while (index < text.length && !text[index].isWhitespace() && url.length < MAX_URL) {
            if (text[index] == '\\' && text.getOrNull(index + 1)?.let(::isAsciiPunctuation) == true) index += 1
            else if (text[index] == '(') depth += 1
            else if (text[index] == ')' && depth-- == 0) break
            url.append(text[index++])
        }
    }
    while (index < text.length && text[index].isWhitespace()) index += 1
    val quote = text.getOrNull(index)
    if (quote == '"' || quote == '\'') {
        index = text.indexOf(quote, index + 1) + 1
        if (index == 0) return null
        while (text.getOrNull(index) == ' ') index += 1
    }
    return if (text.getOrNull(index) == ')' && url.isNotEmpty()) Target(url.toString(), index + 1) else null
}

/** Behind an address that starts here, or the same index when none does. Only ASCII, so that Chinese may follow at once. */
private fun urlEnd(text: String, index: Int): Int {
    val start = listOf("https://", "http://").find { text.startsWith(it, index) } ?: return index
    var end = index + start.length
    while (end < text.length && text[end] in '!'..'~' && text[end] !in "<>`") end += 1
    return if (end > index + start.length) end else index
}

/** Without what more likely belongs to the sentence. */
private fun trimUrl(url: String): String {
    var end = url.length
    var surplus = url.count { it == ')' } - url.count { it == '(' }
    while (end > 0) {
        val last = url[end - 1]
        if (last == ')' && surplus > 0) surplus -= 1 else if (last !in ".,;:!?'\"*_~|") break
        end -= 1
    }
    return url.take(end)
}

/** The length of a `<br>` that starts here, or 0. */
private fun lineBreak(text: String, index: Int): Int =
    listOf("<br>", "<br/>", "<br />").find { text.startsWith(it, index, ignoreCase = true) }?.length ?: 0

private val ENTITIES = mapOf("amp" to "&", "lt" to "<", "gt" to ">", "quot" to "\"", "apos" to "'", "nbsp" to "\u00a0")

/** What an entity stands for, and its length. */
private fun entityAt(text: String, index: Int): Pair<String, Int>? {
    val end = (index + 2..index + 10).find { text.getOrNull(it) == ';' } ?: return null
    val name = text.substring(index + 1, end)
    val length = end + 1 - index
    if (name[0] != '#') return ENTITIES[name]?.let { it to length }
    val isHex = name.getOrNull(1) == 'x' || name.getOrNull(1) == 'X'
    val digits = name.drop(if (isHex) 2 else 1)
    val code = digits.takeIf { it.isNotEmpty() && it[0].isLetterOrDigit() }?.toIntOrNull(if (isHex) 16 else 10) ?: return null
    if (code !in 1..0x10ffff || code in 0xd800..0xdfff) return null
    return String(Character.toChars(code)) to length
}

private fun trimCode(code: String): String {
    val text = code.replace('\n', ' ')
    return if (text.startsWith(' ') && text.endsWith(' ') && text.isNotBlank()) text.substring(1, text.length - 1) else text
}

private enum class Kind { Space, Punctuation, Letter, Chinese }

private fun kindOf(character: Char?): Kind = when {
    character == null || character.isWhitespace() -> Kind.Space
    isAsciiPunctuation(character) || character in '\u2010'..'\u205e' || character in '\u3001'..'\u3003' ||
        character in '\u3008'..'\u301f' || character in '\uff01'..'\uff0f' || character in '\uff1a'..'\uff20' ||
        character in '\uff3b'..'\uff40' || character in '\uff5b'..'\uff65' -> Kind.Punctuation
    character in '\u2e80'..'\ud7ff' || character in '\uf900'..'\ufaff' || character in '\uff00'..'\uffef' -> Kind.Chinese
    else -> Kind.Letter
}

private fun isAsciiPunctuation(character: Char): Boolean =
    character in '!'..'/' || character in ':'..'@' || character in '['..'`' || character in '{'..'~'
