package io.github.bitdan.alula.sync

// Which words stand for files, and how the text of a file is shown line by line. The cases are in
// protocol/behavior/files.json.

/** A file an agent points at. The computer decides whether it may be read. */
public data class FileLink(val path: String, val line: Int?)

/** What the target of a Markdown link says. Null when it is not a file. */
public fun fileLink(target: String): FileLink? {
    val plain = decodePercent(target.trim().removeSurrounding("<", ">")).removePrefix("file://").removePrefix("./")
    // A full path on Windows is often written like one on other systems.
    return parseFile(if (WindowsPath.containsMatchIn(plain)) plain.drop(1) else plain)
}

/** Like [fileLink], for `code`. Most code is not a file, so it has to look more like one. */
public fun fileInCode(text: String): FileLink? {
    val link = parseFile(text) ?: return null
    if (link.path.any { it.isWhitespace() || it in "()[]{}=,;'" }) return null
    val name = link.path.substringAfterLast('/').substringAfterLast('\\')
    val hasFolder = name.length < link.path.length
    return link.takeIf { FileName.matches(name) && (hasFolder || link.line != null) }
}

private val WindowsPath = Regex("""^/[A-Za-z]:[/\\]""")
private val FileName = Regex("""[^.]*.*\.[A-Za-z][A-Za-z0-9_+-]{0,15}""")
private val LineNumber = Regex("""(?:#L(\d{1,8})(?:-L?\d+)?|:(\d{1,8})(?:[-:]\d+)?)$""")

private fun parseFile(text: String): FileLink? {
    val number = LineNumber.find(text)
    val path = if (number == null) text else text.substring(0, number.range.first)
    val line = number?.let { match -> match.groupValues.drop(1).first { it.isNotEmpty() }.toInt() }
    // The only colon of a path is the one after a drive.
    val body = if (path.length > 2 && path[0].isLetter() && path[1] == ':' && path[2] in "/\\") path.drop(2) else path
    val isFile = body.isNotBlank() && body.first() !in "-#" && body.last() !in "/\\" && body.none { it < ' ' || it in ":*?\"<>|`" }
    return if (isFile && line != 0) FileLink(path, line) else null
}

/** What is not encoded properly stays as it is. */
private fun decodePercent(text: String): String {
    if ('%' !in text) return text
    val bytes = text.toByteArray()
    val decoded = java.io.ByteArrayOutputStream(bytes.size)
    var at = 0
    while (at < bytes.size) {
        val code = if (bytes[at] == '%'.code.toByte() && at + 2 < bytes.size) hex(bytes[at + 1]) * 16 + hex(bytes[at + 2]) else -1
        if (code >= 0) decoded.write(code) else decoded.write(bytes[at].toInt())
        at += if (code >= 0) 3 else 1
    }
    return decoded.toString("UTF-8")
}

/** So low that no second digit makes up for it. */
private fun hex(digit: Byte): Int = digit.toInt().toChar().digitToIntOrNull(16) ?: -1000

/** One row of a file. A very long line takes several, and only the first has the [number]. */
public data class TextLine(val number: Int?, val text: String)

public fun textLines(text: String, limit: Int = 1000): List<TextLine> = buildList {
    if (text.isEmpty()) return@buildList
    text.replace("\r\n", "\n").removeSuffix("\n").split('\n').forEachIndexed { index, line ->
        if (line.length <= limit) {
            add(TextLine(index + 1, line))
            return@forEachIndexed
        }
        var start = 0
        while (start < line.length) {
            var end = minOf(start + limit, line.length)
            if (end < line.length && line[end].isLowSurrogate()) end += 1
            add(TextLine(if (start == 0) index + 1 else null, line.substring(start, end)))
            start = end
        }
    }
}

public enum class DiffMark { Place, Added, Deleted, Same }

/** What a line of a diff says. */
public fun diffMark(line: String): DiffMark = when {
    line.startsWith("@@") -> DiffMark.Place
    line.startsWith("+") -> DiffMark.Added
    line.startsWith("-") -> DiffMark.Deleted
    else -> DiffMark.Same
}
