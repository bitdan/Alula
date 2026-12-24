package io.github.bitdan.alula.ui

import io.github.bitdan.alula.markdown.Part
import io.github.bitdan.alula.markdown.StreamingMarkdown
import io.github.bitdan.alula.protocol.Card
import io.github.bitdan.alula.protocol.Entry
import io.github.bitdan.alula.protocol.EntryKind
import io.github.bitdan.alula.protocol.Tokens
import io.github.bitdan.alula.sync.OutgoingMessage
import io.github.bitdan.alula.sync.Row

/**
 * One item of the list. A long answer is many of them, one for each part of its Markdown: the list only
 * lays out what is on the screen, and while an answer is written only its last part changes.
 */
sealed interface ChatItem {
    val key: String

    data class Question(override val key: String, val text: String) : ChatItem

    /** Parts compare by identity, and finished ones stay the same object. */
    data class Answer(override val key: String, val part: Part, val isPlan: Boolean) : ChatItem

    data class Remark(override val key: String, val text: String, val isError: Boolean) : ChatItem

    data class Tool(override val key: String, val entry: Entry) : ChatItem

    /** The text above was cut by the computer. */
    data class Cut(override val key: String, val entry: Entry) : ChatItem

    data class Summary(override val key: String, /** Milliseconds. */ val took: Long?, val tokens: Tokens?) : ChatItem

    data class Outgoing(override val key: String, val message: OutgoingMessage) : ChatItem

    data class Asked(override val key: String, val card: Card) : ChatItem

    data class Working(override val key: String, val since: Long?) : ChatItem

    data class Preparing(override val key: String) : ChatItem
}

/** Turns rows into items, and remembers what it read. For one conversation, and one thread at a time. */
class ChatItems {
    private class Known(val markdown: StreamingMarkdown = StreamingMarkdown(), var row: Row.Said? = null, var items: List<ChatItem> = emptyList())

    private var known = HashMap<String, Known>()

    fun build(rows: List<Row>): List<ChatItem> {
        val next = HashMap<String, Known>()
        val items = rows.flatMap { row ->
            when (row) {
                is Row.Said -> {
                    val entry = known[row.id] ?: Known()
                    next[row.id] = entry
                    if (entry.row?.entry !== row.entry || entry.row?.isLive != row.isLive) {
                        entry.row = row
                        entry.items = describe(row, entry.markdown)
                    }
                    entry.items
                }
                is Row.Outgoing -> listOf(ChatItem.Outgoing(row.id, row.message))
                is Row.Asked -> listOf(ChatItem.Asked(row.id, row.card))
                is Row.Working -> listOf(ChatItem.Working(row.id, row.since))
                Row.Preparing -> listOf(ChatItem.Preparing(row.id))
            }
        }
        known = next
        return items
    }

    private fun describe(row: Row.Said, markdown: StreamingMarkdown): List<ChatItem> = buildList {
        val entry = row.entry
        val id = entry.id
        when (entry.kind) {
            EntryKind.User -> add(ChatItem.Question(id, entry.text))
            EntryKind.Agent, EntryKind.Plan ->
                markdown.update(entry.text).mapTo(this) { ChatItem.Answer("$id/${it.index}", it, entry.kind == EntryKind.Plan) }
            EntryKind.Note, EntryKind.Error -> if (entry.text.isNotEmpty()) add(ChatItem.Remark(id, entry.text, entry.kind == EntryKind.Error))
            EntryKind.Tool -> add(ChatItem.Tool(id, entry))
        }
        if (entry.cut != null && !row.isLive) add(ChatItem.Cut("$id/cut", entry))
        if (entry.took != null || entry.tokens != null) add(ChatItem.Summary("$id/summary", entry.took, entry.tokens))
    }
}
