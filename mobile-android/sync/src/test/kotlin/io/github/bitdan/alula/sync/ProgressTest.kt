package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.count
import io.github.bitdan.alula.protocol.decodeProgress
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.flag
import io.github.bitdan.alula.protocol.list
import io.github.bitdan.alula.protocol.numberOrNull
import io.github.bitdan.alula.protocol.text
import kotlinx.serialization.json.JsonElement
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The pure rules in protocol/behavior/progress.json. */
class ProgressTest {
    private val cases = readBehavior("progress").fields()

    @Test
    fun opensOnlyPullRequests() {
        for ((url, isPage) in cases["pages"].list().map { it.list() }) assertEquals(url.text(), isPage.flag(), isPullPage(url.text()))
    }

    @Test
    fun countsWhatThereIs() {
        fun part(value: JsonElement?) = value.list().map { it.count().toInt() }.takeIf { it.isNotEmpty() }?.let { (part, all) -> PartOf(part, all) }
        for (case in cases["strips"].list().map { it.fields() }) {
            val expected = ProgressCounts(part(case["plan"]), part(case["agents"]), part(case["tasks"]))
            assertEquals(case["name"].text(), expected, countProgress(decodeProgress(case["progress"])))
        }
        assertTrue(countProgress(null).isEmpty)
    }

    @Test
    fun tellsHowLongItTook() {
        for (case in cases["took"].list().map { it.fields() }) {
            assertEquals(case["seconds"].count(), secondsOf(case["since"].count(), case["took"].numberOrNull(), case["now"].count()))
        }
    }
}
