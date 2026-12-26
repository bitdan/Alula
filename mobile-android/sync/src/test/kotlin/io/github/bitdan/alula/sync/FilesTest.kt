package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.count
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.list
import io.github.bitdan.alula.protocol.numberOrNull
import io.github.bitdan.alula.protocol.text
import io.github.bitdan.alula.protocol.textOrNull
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

/** The pure rules in protocol/behavior/files.json. */
class FilesTest {
    private val cases = readBehavior("files").fields()

    private fun casesOf(name: String) = cases[name].list().map { it.list() }

    @Test
    fun findsFiles() {
        for ((name, find) in listOf("links" to ::fileLink, "code" to ::fileInCode)) {
            for ((text, path, line) in casesOf(name)) {
                val expected = path.textOrNull()?.let { FileLink(it, line.numberOrNull()?.toInt()) }
                assertEquals("$name ${text.text()}", expected, find(text.text()))
            }
        }
    }

    @Test
    fun numbersLines() {
        for (case in cases["lines"].list().map { it.fields() }) {
            val expected = case["lines"].list().map { it.list() }.map { (number, text) -> TextLine(number.numberOrNull()?.toInt(), text.text()) }
            assertEquals(expected, textLines(case["text"].text(), case["limit"].count().toInt()))
        }
        // Never in the middle of a character.
        assertEquals(listOf("a\uD83D\uDE00", "b"), textLines("a\uD83D\uDE00b", 2).map { it.text })
        assertTrue(textLines("x".repeat(5000)).all { it.text.length <= 1000 })
    }

    @Test
    fun readsDiffs() = casesOf("marks").forEach { (line, mark) -> assertEquals(mark.text(), diffMark(line.text()).name.lowercase()) }
}
