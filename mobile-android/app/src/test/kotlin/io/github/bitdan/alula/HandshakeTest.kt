package io.github.bitdan.alula

import io.github.bitdan.alula.protocol.RemoteWire
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test

/** Needs the link that `pnpm fake` prints, in ALULA_FAKE_LINK. Skipped without it. */
class HandshakeTest {
    @Test
    fun pairsAndReceivesTheFirstState() {
        val link = System.getProperty("alula.link").orEmpty()
        assumeTrue(link.isNotEmpty())
        val (access, hello) = FakeComputerSession(link).run()
        assertEquals(access, hello.access)
        assertEquals(RemoteWire.VERSION.toLong(), hello.protocol)
        assertTrue(hello.sessions.isNotEmpty())
        println("Connected to ${hello.computer.name}, ${hello.sessions.size} sessions")
    }
}
