package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.Delivery
import io.github.bitdan.alula.protocol.ForkScope
import io.github.bitdan.alula.protocol.count
import io.github.bitdan.alula.protocol.decodeAccess
import io.github.bitdan.alula.protocol.decodeEntry
import io.github.bitdan.alula.protocol.decodeSession
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.flag
import io.github.bitdan.alula.protocol.list
import io.github.bitdan.alula.protocol.text
import io.github.bitdan.alula.protocol.textOrNull
import kotlinx.serialization.json.JsonNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The pure rules in protocol/behavior/lists.json. */
class ListsTest {
    private val cases = readBehavior("lists").fields()

    @Test
    fun groupsSessions() = cases["groups"].list().map { it.fields() }.forEach { case ->
        val groups = groupSessions(case["sessions"].list().map(::decodeSession).map { LocalSession(it.id, it) })
        assertEquals(case["pinned"].list().map { it.text() }, groups.pinned.map { it.key })
        val expected = case["projects"].list().map { it.fields() }.map { group ->
            val counts = group["asking"].count() to group["at"].count()
            listOf(group["name"].text(), group["sessions"].list().map { it.text() }, group["top"].text(), counts)
        }
        val projects = groups.projects.map { group -> listOf(group.name, group.sessions.map { it.key }, group.top.key, group.asking.toLong() to group.at) }
        assertEquals(case["name"].text(), expected, projects)
    }

    @Test
    fun sumsUpWhatHappens() = cases["overview"].list().map { it.fields() }.forEach { case ->
        val overview = overviewOf(case["sessions"].list().map(::decodeSession).map { LocalSession(it.id, it) })
        val parts = mapOf("waiting" to overview.waiting, "running" to overview.running, "finished" to overview.finished)
        for ((part, sessions) in parts) assertEquals("${case["name"].text()}: $part", case[part].list().map { it.text() }, sessions.map { it.key })
    }

    @Test
    fun saysHowFarASessionIs() = cases["briefs"].list().map { it.list() }.forEach { case ->
        val expected = case[1].textOrNull()?.let { Progress.State } ?: case[1].fields().let { line ->
            when {
                "asking" in line -> Progress.Asking(line["asking"].text())
                "step" in line -> Progress.Step(line["step"].count(), line["steps"].count(), line["text"].text())
                else -> Progress.Said(line["said"].text())
            }
        }
        assertEquals(case[0].toString(), expected, progressOf(decodeSession(case[0])))
    }

    @Test
    fun offersWhatCanBeDone() {
        for (case in cases["menus"].list().map { it.fields() }) {
            val actions = actionsFor(decodeSession(case["session"]), decodeAccess(case["access"]), case["in_view"].flag())
            assertEquals(case["name"].text(), case["actions"].list().map { it.text() }, actions.map { it.id })
        }
    }

    @Test
    fun findsSessionsAndNamesModes() {
        for (case in cases["matches"].list().map { it.list() }) {
            assertEquals(case[1].text(), case[2].flag(), matches(decodeSession(case[0]), case[1].text()))
        }
        for (case in cases["modes"].list().map { it.list() }) assertEquals(case[1].textOrNull(), decodeSession(case[0]).modeName)
    }

    @Test
    fun ordersRows() = cases["rows"].list().map { it.fields() }.forEach { case ->
        val outgoing = case["outgoing"].list().map { OutgoingMessage(it.text(), "s", "", Delivery.Queue, 0) }
        val rows = buildRows(case["entries"].list().map(::decodeEntry), outgoing, decodeSession(case["session"]))
        assertEquals(case["rows"].list().map { it.text() }, rows.map { if (it is Row.Said && it.isLive) "${it.id} live" else it.id })
    }

    @Test
    fun findsTheAnswersOfATurn() = cases["answers"].list().map { it.fields() }.forEach { case ->
        val entries = case["entries"].list().map(::decodeEntry)
        for ((id, expected) in case["answers"].fields()) {
            val ids = expected.takeIf { it != JsonNull }?.list()?.map { it.text() }
            assertEquals(case["name"].text(), ids, answersOf(entries, id)?.map { it.id })
        }
        for (scope in listOf(ForkScope.Any, ForkScope.Last)) {
            assertEquals(case["name"].text(), case[scope.wire].list().map { it.text() }.toSet(), forkable(entries, scope))
        }
        assertEquals(emptySet<String>(), forkable(entries, ForkScope.None))
    }

    @Test
    fun writesTimesAndCounts() {
        val now = 1_798_000_000_000
        for (case in cases["ago"].list().map { it.list() }) {
            val ago = case[0].count()
            val written = when (val result = timeAgo(if (ago == 0L) 0 else now - ago, now)) {
                Ago.Unknown -> "unknown"
                Ago.Now -> "now"
                is Ago.Minutes -> "${result.count} minutes"
                is Ago.Hours -> "${result.count} hours"
                is Ago.Days -> "${result.count} days"
                Ago.Earlier -> "earlier"
            }
            assertEquals(case[1].text(), written)
        }
        for (case in cases["counts"].list().map { it.list() }) assertEquals(case[1].text(), formatCount(case[0].count()))
    }

    @Test
    fun splitsLongTextAtLineEnds() {
        val lines = (0 until 500).joinToString("\n") { "line $it" }
        assertEquals(lines, splitIntoChunks(lines, 100).joinToString("\n"))
        val oneLine = "x".repeat(1000)
        assertEquals(oneLine, splitIntoChunks(oneLine, 100).joinToString(""))
        assertTrue(splitIntoChunks(oneLine, 100).all { it.length <= 100 })
        assertEquals(emptyList<String>(), splitIntoChunks(""))
    }
}
