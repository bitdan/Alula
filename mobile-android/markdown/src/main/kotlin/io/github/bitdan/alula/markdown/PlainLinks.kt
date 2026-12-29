package io.github.bitdan.alula.markdown

private val webAddress = Regex("""(?i)(?<![a-z0-9_+./@:-])https?://[^\s\p{Z}\p{Cc}<>"'\\{}\x60，。！？；：（）【】《》“”‘’、]+""")

/** Preserve literal message text, including Markdown marks and punctuation. */
public fun plainLinkSpans(text: String): List<Span> = buildList {
    var offset = 0
    for (match in webAddress.findAll(text)) {
        val raw = match.value
        var parens = raw.count { it == ')' } - raw.count { it == '(' }
        var brackets = raw.count { it == ']' } - raw.count { it == '[' }
        val url = raw.trimEnd { it in ".,;:!?" || it == ')' && parens-- > 0 || it == ']' && brackets-- > 0 }
        val host = url.substringAfter("://").takeWhile { it !in "/?#" }
        if (host.isEmpty() || '@' in host || !(host.first().isLetterOrDigit() || host.first() == '[')) continue
        val start = match.range.first
        if (offset < start) add(Span(text.substring(offset, start)))
        add(Span(url, link = url.substringBefore(':').lowercase() + ":" + url.substringAfter(':')))
        offset = start + url.length
    }
    if (offset < text.length) add(Span(text.substring(offset)))
}
