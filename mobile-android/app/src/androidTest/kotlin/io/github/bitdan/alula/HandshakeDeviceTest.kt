package io.github.bitdan.alula

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import org.junit.Assert.assertTrue
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

/** The same as HandshakeTest on a device, with the link as the instrumentation argument `link`. */
@RunWith(AndroidJUnit4::class)
class HandshakeDeviceTest {
    @Test
    fun pairsAndReceivesTheFirstState() {
        val link = InstrumentationRegistry.getArguments().getString("link").orEmpty()
        assumeTrue(link.isNotEmpty())
        val (_, hello) = FakeComputerSession(link).run()
        assertTrue(hello.sessions.isNotEmpty())
    }
}
