package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.EntryImage
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.Delivery
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.ToolDetail
import io.github.bitdan.alula.protocol.ToolFormat
import io.github.bitdan.alula.protocol.ToolState
import io.github.bitdan.alula.protocol.decodeEntry
import io.github.bitdan.alula.protocol.decodeSession
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class SavingTest {
    private val session = decodeSession(
        Json.parseToJsonElement(
            """{"id": "s7", "record": "claude:3f0c", "title": "修登录", "agent": "claude", "folder": "Winc", "project": {"path": "F:\\Winc", "name": "Winc"},
            "branch": "fix", "state": "running", "since": 5, "touched": 6, "mode": "default", "full_auto": true,
            "modes": [{"id": "default", "name": "默认", "full_auto": true}], "model": "Opus", "effort": "高", "carry": ["codex"], "can": ["steer", "fork_last", "fork_all", "delete"],
            "queue": [{"text": "跑一下", "sent": "x", "cut": 9, "images": 2}], "held": true, "cards": [{"id": "c1", "kind": "plan"}], "muted": true, "pinned": true, "unread": true, "background": true, "pulls": {"count": 2, "state": "open"}}""",
        ),
    )
    private val entry = decodeEntry(
        Json.parseToJsonElement(
            """{"id": "e1", "at": 1, "rev": 2, "kind": "tool", "text": "", "cut": 3, "sent": "y", "took": 4, "tokens": {"input": 5, "output": 6}, "ended": 8, "revert": true,
            "images": [{"image": "ab", "width": 4, "height": 3, "bytes": 9}, {"width": 1, "height": 2}, {}, {"why": "gone"}],
            "tool": {"title": "t", "result": "r", "state": "failed", "detail": "d", "format": "diff", "cut": 7, "file": "src/a.rs"}}""",
        ),
    )

    @Test
    fun readsBackWhatItWrote() {
        val state = ComputerState(name = "PC", access = Access.Operate, sessions = listOf(LocalSession("k", session, isGone = true)))
        val computer = decodeComputer(encodeComputer("one", state))
        assertEquals(listOf("one", "PC", Access.Operate), listOf(computer.epoch, computer.name, computer.access))
        // Cards may have been answered elsewhere by the time this is read.
        assertEquals(listOf(LocalSession("k", session.copy(cards = emptyList()), isGone = true)), computer.sessions)

        val conversation = Conversation("g", 9, true, listOf(entry))
        assertEquals(conversation, decodeConversation(encodeConversation(conversation)))

        val failures = listOf(null, SendFailure.SessionGone, SendFailure.TooLong, SendFailure.Refused(ErrorCode.Forbidden))
        val messages = failures.map { OutgoingMessage("id", "k", "文字", Delivery.Now, 1, SendState.Failed, "one", it) }
        assertEquals(messages, decodeOutbox(encodeOutbox(messages)))
        val drafts = mapOf("k" to Draft("草稿", listOf("引用"), listOf(LocalImage("i", 3, "AQ==", EntryImage.Here("ab", 4, 3, 3)))))
        assertEquals(drafts, decodeDrafts(encodeDrafts(drafts)))
    }

    /** An earlier version did not write down the file of a tool. */
    @Test
    fun readsAConversationWithoutTheFileOfATool() {
        val saved = """{"gen": "g", "rev": 9, "more": true, "entries": [{"id": "e1", "at": 1, "rev": 2, "kind": "tool", "text": "",
            "tool": {"title": "t", "result": "r", "state": "ok", "detail": "d", "format": "diff"}}]}"""
        val conversation = decodeConversation(Json.parseToJsonElement(saved))
        assertEquals(listOf("g", 9L, true, 1), listOf(conversation.gen, conversation.rev, conversation.more, conversation.entries.size))
        assertEquals(ToolDetail("t", "r", ToolState.Ok, "d", ToolFormat.Diff, null, file = null), conversation.entries.first().tool)
    }

    @Test
    fun treatsDamagedFilesAsNone() {
        val store = MemoryStorage().open("x")
        store.write("a", "{".toByteArray())
        assertNull(store.readJson("a"))
        assertNull(store.readJson("b"))
    }

    @Test
    fun keepsOnlyTheEnd() {
        val conversation = Conversation("g", 9, false, List(60) { entry.copy(id = "e$it", at = it.toLong()) })
        assertEquals(trim(conversation, 2), cacheTail(conversation, 2))
        assertEquals(trim(conversation, 1), cacheTail(conversation, 0))
        assertEquals(trim(conversation, 50), validatedCache(conversation))
        assertNull(validatedCache(conversation.copy(entries = listOf(entry, entry))))
        assertNull(validatedCache(conversation.copy(rev = 1)))
        val trimmed = trim(conversation, 50)
        assertEquals(listOf(true, 50, "e10"), listOf(trimmed.more, trimmed.entries.size, trimmed.entries.first().id))
        assertEquals(conversation, trim(conversation, 60))
    }

    @Test
    fun resendOnlyWithinKnownLifetime() {
        val message = OutgoingMessage("id", "k", "x", Delivery.Queue, 1000, SendState.Sent, epoch = "one")
        fun state(now: Long) = afterReconnect(listOf(message), "one", now).single().state
        assertEquals(SendState.Unsure, state(Long.MIN_VALUE))
        assertEquals(SendState.Waiting, state(1000))
        assertEquals(SendState.Waiting, state(1000L + 86_399_999))
        assertEquals(SendState.Unsure, state(1000L + 86_400_000))
    }

    /** The app ended between a greeting and the resend that follows it, and the computer restarted since. */
    @Test
    fun doesNotResendWhatLeftBeforeInAnotherRun() {
        val message = OutgoingMessage("id", "k", "x", Delivery.Queue, 0, SendState.Waiting, epoch = "one")
        assertEquals(SendState.Waiting, afterReconnect(listOf(message), "one", 1).single().state)
        assertEquals(SendState.Unsure, afterReconnect(listOf(message), "two", 1).single().state)
    }
}
