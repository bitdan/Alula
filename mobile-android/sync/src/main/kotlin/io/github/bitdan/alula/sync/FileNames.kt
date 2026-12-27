package io.github.bitdan.alula.sync

/** Room is left for a number, when there already is a file of that name. File systems take 255. */
private const val LONGEST_NAME = 200
private const val LONGEST_EXTENSION = 20

/** Not allowed in a name on one system or another, and the file may go on to any of them. */
private const val FORBIDDEN = "<>:\"|?*"

/** Turns a name from elsewhere into one that stays in the folder it is put in. Never empty. */
public fun safeFileName(given: String): String {
    val last = given.split('/', '\\').lastOrNull { part -> part.any { it != '.' && !it.isWhitespace() } }.orEmpty()
    val plain = last.filterNot { it.isISOControl() || isInvisible(it) }.map { if (it in FORBIDDEN) '_' else it }.joinToString("")
    // One that begins with a dot would be hidden from the user.
    val name = shorten(plain.trim { it.isWhitespace() }.trimStart('.')).trimEnd { it == '.' || it.isWhitespace() }
    return name.ifEmpty { "file" }
}

/** Some of these turn the direction of the text around, and make an `exe` look like a picture. */
private fun isInvisible(char: Char): Boolean =
    char in '\u200B'..'\u200F' || char in '\u202A'..'\u202E' || char in '\u2060'..'\u2069' || char == '\uFEFF' || char == '\u061C'

/** Counts bytes, and keeps the extension. */
private fun shorten(name: String): String {
    if (name.toByteArray().size <= LONGEST_NAME) return name
    val extension = name.substringAfterLast('.', "").let { if (it.isEmpty() || it.toByteArray().size > LONGEST_EXTENSION) "" else ".$it" }
    var stem = name.removeSuffix(extension)
    while ((stem + extension).toByteArray().size > LONGEST_NAME) {
        stem = stem.dropLast(if (stem.last().isLowSurrogate()) 2 else 1)
    }
    return stem + extension
}
