package io.github.bitdan.alula.ui

import io.github.bitdan.alula.protocol.ArchivedSession
import io.github.bitdan.alula.protocol.Project
import java.time.Instant
import java.time.ZoneOffset
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotSame
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class ChatNavigationTest {
    @Test
    fun archivedTimeUsesLocalDayAndYear() {
        val now = Instant.parse("2026-01-01T17:00:00Z").toEpochMilli()
        fun time(hoursAgo: Int) = archiveTime(now - hoursAgo * 3_600_000L, now, ZoneOffset.ofHours(8))
        assertEquals("01:00", time(0))
        assertEquals("01-01 23:00", time(2))
        assertEquals("2025-12-31 23:00", time(26))
    }

    @Test
    fun archiveUsesProjectPathBeforeFolder() {
        val session = ArchivedSession("1", "Chat", "codex", "repo", Project("/a/repo", "repo"), null, 1L, emptySet())
        assertTrue(session.inProject(null))
        assertTrue(session.inProject("/a/repo"))
        assertFalse(session.inProject("/b/repo"))
        assertFalse(session.inProject("repo"))
        assertTrue(session.copy(project = null).inProject("repo"))
    }

    @Test
    fun leavingSearchRestoresListAndClearsFilters() {
        val memory = ChatListMemory()
        val list = memory.scroll
        memory.isSearching = true
        memory.filter = ChatFilter.Running
        memory.query.edit { append("repo") }
        assertNotSame(list, memory.scroll)
        memory.endSearch()
        assertSame(list, memory.scroll)
        assertFalse(memory.isSearching)
        assertEquals(ChatFilter.All, memory.filter)
        assertEquals("", memory.query.text.toString())
    }
}
