package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.isAddress

// An address that the user writes by hand. It has to come out the way the computer writes it, or the same
// address would be there twice once the computer lists it as well.

/** Null unless it is an IP address, with or without a port. [port] is for one without. */
internal fun readWrittenAddress(text: String, port: String): String? {
    // As a Chinese keyboard writes them.
    val written = text.trim().replace('。', '.').replace('：', ':')
    val isBare = !written.startsWith("[") && written.count { it == ':' } > 1
    val end = if (written.startsWith("[")) written.indexOf(']') + 1 else if (isBare) written.length else written.indexOf(':')
    val host = if (end > 0) written.take(end) else written
    val rest = written.drop(host.length)
    val ip = if (isBare || host.startsWith("[")) {
        readIpv6(host.removeSurrounding("[", "]"))?.let { "[$it]" }
    } else {
        host.takeIf(::isIpv4)
    }
    if (ip == null || (rest.isNotEmpty() && !rest.startsWith(":"))) return null
    return "$ip:${if (rest.isEmpty()) port else rest.drop(1)}".takeIf(::isAddress)
}

private fun isIpv4(text: String): Boolean {
    val parts = text.split(".")
    return parts.size == 4 && parts.all { part -> part.length in 1..3 && part.all { it in '0'..'9' } && part.toInt() <= 255 && (part == "0" || part[0] != '0') }
}

/** In the usual short form of RFC 5952, or null. */
private fun readIpv6(text: String): String? {
    val halves = text.split("::")
    if (halves.size > 2) return null
    val (before, after) = halves.map { half -> if (half.isEmpty()) emptyList() else half.split(":") }.let { it[0] to it.getOrElse(1) { emptyList() } }
    val missing = 8 - before.size - after.size
    if (if (halves.size == 2) missing < 1 else missing != 0) return null
    val groups = (before + List(missing) { "0" } + after).map { group ->
        if (group.length !in 1..4) return null
        group.toIntOrNull(16)?.takeIf { group[0] != '-' && group[0] != '+' } ?: return null
    }
    // The longest run of zeros, the first of several, but never a single one.
    val runs = groups.indices.map { start -> groups.drop(start).takeWhile { it == 0 }.size }
    val length = runs.max()
    val hex = { some: List<Int> -> some.joinToString(":") { it.toString(16) } }
    if (length < 2) return hex(groups)
    val start = runs.indexOf(length)
    return "${hex(groups.take(start))}::${hex(groups.drop(start + length))}"
}
