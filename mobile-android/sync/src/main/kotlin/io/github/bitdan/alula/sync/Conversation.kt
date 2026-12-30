package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.EarlierEntries
import io.github.bitdan.alula.protocol.EntriesUpdate
import io.github.bitdan.alula.protocol.Entry
import io.github.bitdan.alula.protocol.EntryAppend

/** This device's copy of the end of one conversation. Entries are in order of `at`. */
public data class Conversation(val gen: String, val rev: Long, val more: Boolean, val entries: List<Entry>)

/** The answer to `session.open`. Null means the copy cannot take it: open again without one. */
internal fun applyOpened(current: Conversation?, update: EntriesUpdate): Conversation? {
    return mergeWithAppends(current, update, opening = true)
}

private fun mergeUpdate(current: Conversation?, update: EntriesUpdate): Conversation? {
    if (update.gen.isBlank() || update.rev < 0) return null
    if (update.entries.any { it.id.isBlank() || it.at < 0 || it.rev !in 0..update.rev }) return null
    if (update.reset) {
        if (update.append.isNotEmpty() || (update.more && update.entries.isEmpty())) return null
        return replaceWith(update)
    }
    if (current == null || current.gen != update.gen) return null
    if (update.rev < current.rev) return null
    return current.copy(rev = update.rev, entries = mergeEntries(current.entries, update.entries))
}

/**
 * An `entries` event. Null means something was missed: keep the copy as it is and open again with its
 * `gen` and `rev`. Nothing of the event is applied then, or the new `rev` would hide the very change
 * that was missed.
 */
internal fun applyUpdate(current: Conversation?, update: EntriesUpdate): Conversation? {
    // Only an open reply can correct a cursor ahead of the computer. A late event cannot.
    if (current != null && current.gen == update.gen && update.rev <= current.rev) return current
    return mergeWithAppends(current, update, opening = false)
}

private fun mergeWithAppends(current: Conversation?, update: EntriesUpdate, opening: Boolean): Conversation? {
    val merged = mergeUpdate(current, update) ?: return null
    if (update.reset || update.append.isEmpty()) return merged
    val entries = merged.entries.toMutableList()
    for (append in update.append) {
        if (append.id.isBlank() || append.base < 0 || append.rev <= append.base || append.rev > update.rev) return null
        val index = indexOf(entries, append.id)
        if (index < 0) {
            if (opening) return null
            continue
        }
        if (entries[index].rev >= append.rev) continue
        if (entries[index].rev != append.base) return null
        entries[index] = appendTo(entries[index], append)
    }
    return merged.copy(entries = entries)
}

/** An older page. Ignored when the conversation was replaced while it was on its way. */
internal fun applyEarlier(current: Conversation, gen: String, page: EarlierEntries): Conversation {
    if (current.gen != gen) return current
    val known = current.entries.mapTo(HashSet()) { it.id }
    val earlier = page.entries.filter { it.id !in known }
    return current.copy(more = page.more, entries = (earlier + current.entries).sortedBy { it.at })
}

/** The newest entries, few enough to keep on the device. */
internal fun trim(conversation: Conversation, count: Int): Conversation {
    if (conversation.entries.size <= count) return conversation
    return conversation.copy(more = true, entries = conversation.entries.takeLast(count))
}

private fun replaceWith(update: EntriesUpdate) = Conversation(update.gen, update.rev, update.more, update.entries)

private fun mergeEntries(current: List<Entry>, incoming: List<Entry>): List<Entry> {
    if (incoming.isEmpty()) return current
    val merged = current.toMutableList()
    val earliest = current.firstOrNull()?.at ?: -1
    for (entry in incoming) {
        val index = indexOf(merged, entry.id)
        if (index >= 0) {
            if (entry.rev > merged[index].rev) merged[index] = entry
            continue
        }
        // Older than everything here: it belongs to a page that was not loaded yet.
        if (entry.at < earliest) continue
        merged.add(merged.indexOfLast { it.at <= entry.at } + 1, entry)
    }
    return merged
}

/** From the end, because changes nearly always hit the newest entries. */
private fun indexOf(entries: List<Entry>, id: String): Int = entries.indexOfLast { it.id == id }

private fun appendTo(entry: Entry, append: EntryAppend): Entry = entry.copy(
    rev = append.rev,
    text = entry.text + append.text,
    cut = append.cut,
    tool = entry.tool?.let { it.copy(detail = it.detail + append.detail, cut = append.detailCut) },
)
