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
        val addresses = listOf(KnownAddress("a:1", isProven = true), KnownAddress("b:1"), written)
        assertEquals(addresses, decodeKnownAddresses(encodeAddresses(addresses)))
        assertEquals(listOf(KnownAddress("a:1")), decodeKnownAddresses(Json.parseToJsonElement("""[{"address": "a:1", "source": "later"}]""")))
    }

    @Test
    fun neverGivesUpWhatTheUserWrote() {
        val known = listOf(KnownAddress("a:1"), written)
        val many = List(8) { "b$it:1" }
        assertEquals(many.take(6) + listOf("a:1", written.address), afterListing(known, "a:1", many).map { it.address })
    }

    @Test
    fun dropsWhatIsLeastLikelyToBeMissed() {
        val home = listOf(KnownAddress("a:1", isProven = true), KnownAddress("b:1"), KnownAddress("c:1"))
        val away = listOf(KnownAddress("100.64.0.1:1", isProven = true), KnownAddress("100.64.0.2:1"), KnownAddress("[FD7A:115C:A1E0::1]:1"))
        val left = { count: Int -> afterListing(home + away, "e0:1", List(count) { "e$it:1" }).drop(count).map { it.address } }
        val (proven, unproven) = away.map { it.address }
        assertEquals(listOf("a:1", "b:1", proven, unproven, away[2].address), left(3))
        assertEquals(listOf("a:1", proven, unproven, away[2].address), left(4))
        assertEquals(listOf(proven, unproven, away[2].address), left(5))
        assertEquals(listOf(proven, unproven), left(6))
        assertEquals(listOf(proven), left(7))
    }

    /** What an earlier version saved is not known to have worked. */
    @Test
    fun keepsWhatTheComputerDoesNotList() {
        var known = listOf(KnownAddress("192.168.1.5:1"), KnownAddress("100.64.0.1:1"))
        repeat(5) { known = afterGreeting(known, "192.168.1.5:1", listOf("192.168.1.5:1")) }
        assertEquals(listOf("192.168.1.5:1", "100.64.0.1:1"), known.map { it.address })
    }
}
