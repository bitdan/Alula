package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.decodeEntries
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class ConversationTest {
    private fun update(json: String) = decodeEntries(Json.parseToJsonElement(json))

    private val current = checkNotNull(applyOpened(null, update(
        """{"gen":"g","rev":10,"reset":true,"entries":[{"id":"e","at":0,"rev":10,"text":"current"}]}""",
    )))

    @Test
    fun authoritativeResetRepairsACursorAheadOfTheComputer() {
        val packet = update("""{"gen":"g","rev":2,"reset":true,"entries":[{"id":"e","at":0,"rev":2,"text":"fixed"}]}""")
        val fixed = checkNotNull(applyOpened(current, packet))
        assertEquals(2L, fixed.rev)
        assertEquals("fixed", fixed.entries.single().text)
    }

    @Test
    fun rejectsAnOpenReplyWithNoGeneration() {
        val packet = update("""{"rev":11,"reset":true,"entries":[]}""")
        assertNull(applyOpened(current, packet))
    }

    @Test
    fun rejectsARewindingDelta() {
        val packet = update("""{"gen":"g","rev":7,"reset":false,"entries":[]}""")
        assertNull(applyOpened(current, packet))
    }

    @Test
    fun rejectsAnEntryAheadOfTheCursor() {
        val packet = update("""{"gen":"g","rev":11,"entries":[{"id":"e","at":0,"rev":12,"text":"bad"}]}""")
        assertNull(applyUpdate(current, packet))
    }

    @Test
    fun rejectsAnInvalidAppendWithoutMergingOtherEntries() {
        val packet = update("""{"gen":"g","rev":11,"entries":[{"id":"x","at":1,"rev":11}],"append":[{"id":"e","base":10,"rev":12,"text":"bad"}]}""")
        assertNull(applyUpdate(current, packet))
    }

    @Test
    fun aNewGenerationCanStartAtZero() {
        val packet = update("""{"gen":"new","rev":0,"reset":true,"entries":[]}""")
        assertEquals(Conversation("new", 0, false, emptyList()), applyUpdate(current, packet))
    }
}
