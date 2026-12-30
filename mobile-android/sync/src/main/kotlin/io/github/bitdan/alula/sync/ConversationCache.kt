package io.github.bitdan.alula.sync

// Keep a contiguous suffix. Always retain the newest entry so pagination has an anchor.
internal fun cacheTail(conversation: Conversation, budget: Int = 512 * 1024): Conversation {
    var left = budget
    var kept = 0
    for (entry in conversation.entries.asReversed()) {
        if (kept == 50) break
        left -= entry.text.encodeToByteArray().size
        left -= entry.tool?.detail?.encodeToByteArray()?.size ?: 0
        if (left < 0 && kept > 0) break
        kept++
    }
    return trim(conversation, kept)
}

internal fun validatedCache(conversation: Conversation): Conversation? {
    if (conversation.gen.isBlank() || conversation.rev < 0 || (conversation.more && conversation.entries.isEmpty())) return null
    val ids = mutableSetOf<String>()
    var last = -1L
    for (entry in conversation.entries) {
        if (entry.id.isBlank() || !ids.add(entry.id) || entry.at <= last || entry.rev !in 0..conversation.rev) return null
        last = entry.at
    }
    return cacheTail(conversation)
}
