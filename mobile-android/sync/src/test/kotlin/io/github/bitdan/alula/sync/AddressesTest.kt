package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.Platform
import io.github.bitdan.alula.protocol.toBase64Url
import kotlinx.serialization.json.Json
import org.junit.Assert.assertEquals
import org.junit.Test

/** What the scripts in protocol/behavior cannot say. */
class AddressesTest {
    private val written = KnownAddress("10.0.0.9:27866", AddressSource.User)

    @Test
    fun readsWhatAnEarlierVersionSaved() {
        val storage = MemoryStorage()
        val id = toBase64Url(random(32))
        val saved = """{"computers": [{"id": "$id", "name": "PC", "addresses": ["192.168.1.5:27866", "[fd00::5]:27866"]}], "selected": "$id"}"""
        storage.open(null).write("computers", saved.toByteArray())
        val paired = PairedComputers(storage, World().App(), Platform.Android, "test").also { it.load() }
        assertEquals(listOf(id), paired.state.value.computers.map { it.id })
        assertEquals(listOf(KnownAddress("192.168.1.5:27866"), KnownAddress("[fd00::5]:27866")), paired.state.value.selected?.knownAddresses)
    }

    @Test
    fun readsBackWhatItWrote() {
        val addresses = listOf(KnownAddress("a:1", isProven = true), KnownAddress("b:1", isMissing = true), written)
        assertEquals(addresses, decodeKnownAddresses(encodeAddresses(addresses)))
        assertEquals(listOf(KnownAddress("a:1")), decodeKnownAddresses(Json.parseToJsonElement("""[{"address": "a:1", "source": "later"}]""")))
    }

    @Test
    fun neverGivesUpWhatTheUserWrote() {
        val known = listOf(KnownAddress("a:1"), written.copy(isMissing = true))
        assertEquals(written.address, afterGreeting(known, "a:1", listOf("a:1")).last().address)
        val many = List(8) { "b$it:1" }
        assertEquals(many.take(6) + listOf("a:1", written.address), afterListing(known, "a:1", many).map { it.address })
    }

    @Test
    fun dropsTheOldestUnprovenFirst() {
        val known = listOf(KnownAddress("a:1"), KnownAddress("b:1"), KnownAddress("c:1", isProven = true), KnownAddress("d:1", isProven = true))
        val listed = List(5) { "e$it:1" }
        assertEquals(listed + listOf("a:1", "c:1", "d:1"), afterListing(known, "e0:1", listed).map { it.address })
        val more = List(7) { "e$it:1" }
        assertEquals(more + "c:1", afterListing(known, "e0:1", more).map { it.address })
    }
}
