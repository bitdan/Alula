package io.github.bitdan.alula.sync

import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.connection.ProbeOutcome
import io.github.bitdan.alula.connection.ProbeResult
import io.github.bitdan.alula.protocol.Platform
import io.github.bitdan.alula.protocol.toBase64Url
import io.github.bitdan.alula.sync.World.HostState
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

private const val HOME = "192.168.1.5:27866"
private const val AWAY = "100.64.0.1:27866"

class DiagnosisTest {
    private val world = World()
    private val storage = MemoryStorage()
    private val id = toBase64Url(world.computerKeys.publicKey)
    private val requests = mutableListOf<String>()

    private fun load(vararg addresses: String): PairedComputers {
        val known = addresses.joinToString { "\"$it\"" }
        val saved = """{"computers": [{"id": "$id", "name": "Secret PC", "addresses": [$known]}], "selected": "$id"}"""
        storage.open(null).write("computers", saved.toByteArray())
        world.onRequest = { connection, request ->
            val op = request.jsonObject["op"]?.jsonPrimitive?.content.orEmpty()
            requests += op
            if (op == "hello") {
                val data = Json.parseToJsonElement("""{"protocol": 1, "epoch": "one", "access": "operate", "computer": {"name": "PC"}, "sessions": []}""")
                connection.send(record("t" to JsonPrimitive("res"), "id" to request.jsonObject.getValue("id"), "ok" to JsonPrimitive(true), "data" to data))
            }
        }
        return PairedComputers(storage, world.App(), Platform.Android, "test").also { it.load() }
    }

    private fun PairedComputers.addresses() = state.value.computers.single().knownAddresses

    private fun PairedComputers.status() = state.value.computers.single().computer.state.value.status

    private fun Diagnosis.outcomes() = state.value.results.mapValues { it.value?.outcome }

    @Test
    fun tellsApartWhatHappens() {
        val hosts = listOf(HostState.Refusing, HostState.Silent, HostState.Stranger, HostState.Web, HostState.Dropping, HostState.GivingUp)
        val addresses = hosts.indices.map { "10.0.0.${it + 1}:27866" }
        world.hosts += addresses.zip(hosts)
        val paired = load(*addresses.toTypedArray())
        val diagnosis = Diagnosis(paired, id).also { it.start() }
        world.pass(1000)
        // Those that take longer do not hold up the others.
        val soon = listOf(ProbeOutcome.Refused, null, ProbeOutcome.Stranger, ProbeOutcome.Stranger, ProbeOutcome.Dropped, null)
        assertEquals(soon, addresses.map { diagnosis.outcomes()[it] })
        assertTrue(diagnosis.state.value.isChecking)
        world.pass(8000)
        // A proxy app that gave up after some seconds got no answer either.
        val all = soon.map { it ?: ProbeOutcome.Silent }
        assertEquals(all, addresses.map { diagnosis.outcomes()[it] })
        assertFalse(diagnosis.state.value.isChecking)
        assertEquals(5000L, diagnosis.state.value.results[addresses[5]]?.took)
    }

    @Test
    fun connectsAsSoonAsOneAddressWorks() {
        world.hosts[HOME] = HostState.Silent
        val paired = load(HOME, AWAY)
        // Long enough that the next try is far away.
        world.pass(60_000)
        assertEquals(LinkStatus.Unreachable, paired.status())
        world.hosts[AWAY] = HostState.Answering
        val diagnosis = Diagnosis(paired, id).also { it.start() }
        world.pass()
        assertEquals(ProbeOutcome.Works, diagnosis.outcomes()[AWAY])
        assertEquals(LinkStatus.Online, paired.status())
        assertEquals(listOf("hello"), requests)
    }

    @Test
    fun checksAgainWhatCannotBeTrueAnyMore() {
        world.hosts[HOME] = HostState.Refusing
        val paired = load(HOME)
        val diagnosis = Diagnosis(paired, id).also { it.start() }
        world.pass(100)
        diagnosis.refresh()
        assertFalse(diagnosis.state.value.isChecking)
        // The computer comes back by itself, and lists another address.
        world.hosts[HOME] = HostState.Answering
        world.pass(10_000)
        assertEquals(LinkStatus.Online, paired.status())
        assertEquals(ProbeOutcome.Refused, diagnosis.outcomes()[HOME])
        paired.changeAddresses(id) { it + KnownAddress(AWAY) }
        diagnosis.refresh()
        world.pass(8000)
        assertEquals(mapOf(HOME to ProbeOutcome.Works, AWAY to ProbeOutcome.Silent), diagnosis.outcomes())
        // Not while nobody looks.
        diagnosis.stop()
        paired.changeAddresses(id) { it + KnownAddress("10.0.0.1:1") }
        diagnosis.refresh()
        assertFalse(diagnosis.state.value.isChecking)
    }

    @Test
    fun leavesTheConnectionAlone() {
        world.hosts[HOME] = HostState.Answering
        world.hosts[AWAY] = HostState.Answering
        val paired = load(HOME, AWAY)
        world.pass()
        val connection = world.connections.single()
        val diagnosis = Diagnosis(paired, id).also { it.start() }
        world.pass(1000)
        assertEquals(mapOf(HOME to ProbeOutcome.Works, AWAY to ProbeOutcome.Works), diagnosis.outcomes())
        assertSame(connection, world.connections.single())
        // The computer has heard nothing of it: nothing was said after the handshake.
        assertEquals(listOf("hello"), requests)
        assertEquals(LinkStatus.Online, paired.status())
    }

    @Test
    fun doesNotPushOutAnotherDevice() {
        world.hosts[HOME] = HostState.Answering
        val paired = load(HOME)
        world.pass()
        world.connections.single().send(Json.parseToJsonElement("""{"t": "event", "event": "bye", "data": {"reason": "replaced"}}"""))
        world.pass()
        assertEquals(LinkStatus.Replaced, paired.status())
        Diagnosis(paired, id).start()
        world.pass(1000)
        assertEquals(LinkStatus.Replaced, paired.status())
        assertEquals(listOf("hello"), requests)
    }

    @Test
    fun stopsWhenTheUserLeaves() {
        world.hosts[HOME] = HostState.Refusing
        val paired = load(HOME, AWAY)
        world.pass(60_000)
        val diagnosis = Diagnosis(paired, id).also { it.start() }
        world.pass(100)
        diagnosis.stop()
        val opened = world.opened.size
        world.hosts[AWAY] = HostState.Answering
        world.pass(100)
        // What was found out stays, and the rest is no longer waited for.
        assertEquals(mapOf(HOME to ProbeOutcome.Refused), diagnosis.outcomes())
        assertEquals(opened, world.opened.size)
        assertEquals(emptyList<String>(), requests)
    }

    @Test
    fun saysWhenThereIsNoNetwork() {
        val paired = load(HOME, AWAY)
        val diagnosis = Diagnosis(paired, id).also { it.start() }
        world.pass(100)
        paired.setNetwork(false)
        world.pass(8000)
        assertEquals(setOf(ProbeOutcome.NoNetwork), diagnosis.outcomes().values.toSet())
        val opened = world.opened.size
        diagnosis.start()
        world.pass()
        assertEquals(setOf(ProbeOutcome.NoNetwork), diagnosis.outcomes().values.toSet())
        assertEquals(opened, world.opened.size)
    }

    @Test
    fun addsWhatTheUserWrites() {
        world.hosts[AWAY] = HostState.Answering
        val paired = load(HOME)
        val diagnosis = Diagnosis(paired, id).also { it.start() }
        assertEquals(AddressProblem.Invalid, diagnosis.add("my computer"))
        assertNull(diagnosis.add("100.64.0.1"))
        world.pass(100)
        assertEquals(ProbeOutcome.Works, diagnosis.outcomes()[AWAY])
        assertEquals(listOf(HOME, AWAY), paired.addresses().map { it.address })
        assertEquals(AddressSource.User, paired.addresses()[1].source)
        assertEquals(LinkStatus.Online, paired.status())
        // Still there after a restart.
        val saved = PairedComputers(storage, World().App(), Platform.Android, "test").also { it.load() }
        assertEquals(paired.addresses(), saved.addresses())
        // The computer lists it as well later on.
        val listed = afterListing(paired.addresses(), AWAY, listOf(AWAY, HOME))
        assertEquals(listOf(AWAY to AddressSource.User, HOME to AddressSource.Computer), listed.map { it.address to it.source })
    }

    @Test
    fun keepsAnAddressOnceWhenTheUserWritesItToo() {
        val paired = load(HOME, AWAY)
        val diagnosis = Diagnosis(paired, id)
        assertNull(diagnosis.add(HOME))
        assertEquals(listOf(HOME to AddressSource.User, AWAY to AddressSource.Computer), paired.addresses().map { it.address to it.source })
    }

    @Test
    fun givesUpNothingForANewOne() {
        val many = List(8) { "10.0.0.${it + 1}:27866" }
        val paired = load(*many.toTypedArray())
        val diagnosis = Diagnosis(paired, id).also { it.start() }
        assertEquals(AddressProblem.TooMany, diagnosis.add(AWAY))
        assertEquals(many, paired.addresses().map { it.address })
        assertNull(diagnosis.add(many[3]))
        diagnosis.remove(many[0])
        assertNull(diagnosis.add(AWAY))
        assertEquals(many.drop(1) + AWAY, paired.addresses().map { it.address })
        assertEquals((many.drop(1) + AWAY).toSet(), diagnosis.state.value.results.keys)
    }

    @Test
    fun keepsTheLastAddress() {
        val paired = load(HOME, AWAY)
        val diagnosis = Diagnosis(paired, id).also { it.start() }
        diagnosis.remove(HOME)
        diagnosis.remove(AWAY)
        assertEquals(listOf(AWAY), paired.addresses().map { it.address })
        // What was removed while being checked does not come back.
        world.pass(10_000)
        assertEquals(setOf(AWAY), diagnosis.state.value.results.keys)
    }

    @Test
    fun readsAddresses() {
        val read = { text: String -> readWrittenAddress(text, "27866") }
        assertEquals("192.168.1.5:27866", read(" 192.168.1.5 "))
        assertEquals("192.168.1.5:80", read("192。168。1。5：80"))
        assertEquals("[fd7a:115c:a1e0::1]:27866", read("FD7A:115C:A1E0:0:0:0:0:1"))
        assertEquals("[fd7a:115c:a1e0::1]:9", read("[fd7a:115c:a1e0:0000::1]:9"))
        assertEquals("[::1]:27866", read("[::1]"))
        assertEquals("[fd00::1:0:0:1]:27866", read("fd00:0:0:0:1:0:0:1"))
        assertEquals("[1:0:2:3:4:5:6:7]:27866", read("1:0:2:3:4:5:6:7"))
        val wrong = listOf(
            "", "computer", "192.168.1", "192.168.1.256", "192.168.1.05", "192.168.1.5:", "192.168.1.5:0", "192.168.1.5:65536",
            "192.168.1.5/x", "user@192.168.1.5", "fd00::1::2", "fd00:1", "[fd00::1", "[fd00::1]80", "12345::1", "-1::1", "1:2:3:4:5:6:7:8:9", "::1%eth0",
        )
        for (text in wrong) assertNull(text, read(text))
    }

    @Test
    fun sumsUp() {
        val sum = { outcomes: List<ProbeOutcome?>, status: LinkStatus ->
            judge(DiagnosisState(outcomes.withIndex().associate { (index, one) -> "$index:1" to one?.let { ProbeResult(it, 0) } }), status)
        }
        val (silent, refused, dropped) = listOf(ProbeOutcome.Silent, ProbeOutcome.Refused, ProbeOutcome.Dropped)
        assertEquals(Verdict.Checking, sum(listOf(silent, null), LinkStatus.Unreachable))
        assertEquals(Verdict.Works, sum(listOf(null, ProbeOutcome.Works), LinkStatus.Connecting))
        assertEquals(Verdict.TurnedDown, sum(listOf(ProbeOutcome.Works), LinkStatus.UpdateApp))
        assertEquals(Verdict.Connected, sum(listOf(silent, silent), LinkStatus.Online))
        assertEquals(Verdict.Silent, sum(listOf(silent, silent), LinkStatus.Unreachable))
        assertEquals(Verdict.Refused, sum(listOf(silent, dropped, refused), LinkStatus.Unreachable))
        assertEquals(Verdict.Dropped, sum(listOf(ProbeOutcome.Stranger, dropped, silent), LinkStatus.Unreachable))
        assertEquals(Verdict.Stranger, sum(listOf(silent, ProbeOutcome.Stranger), LinkStatus.Unreachable))
        assertEquals(Verdict.NoNetwork, sum(listOf(ProbeOutcome.NoNetwork, silent), LinkStatus.NoNetwork))
    }

    @Test
    fun reportsNothingPrivate() {
        world.hosts[HOME] = HostState.Refusing
        val paired = load(HOME, AWAY)
        paired.setNetwork(false)
        paired.setNetwork(true)
        val diagnosis = Diagnosis(paired, id).also { it.start() }
        assertNull(diagnosis.add("fd00::1"))
        world.pass(60_000)
        diagnosis.remove(AWAY)
        paired.changeAddresses(id) { it + KnownAddress(AWAY) }
        val text = report(paired.addresses(), null, paired.status(), diagnosis.state.value, "1.2.3", "Android 15")
        val expected = """
            Alula 1.2.3, Android 15
            Connection: unreachable
            1. LAN IPv4 (port 27866): refused, 0 ms
            2. LAN IPv6 (port 27866, added by hand): silent, 8000 ms
            3. Tailscale IPv4 (port 27866): not checked
        """.trimIndent()
        assertEquals(expected, text)
    }
}
