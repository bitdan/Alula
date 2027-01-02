package io.github.bitdan.alula

import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.bitdan.alula.platform.probeQuic
import org.junit.Assume.assumeTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class QuicDeviceTest {
    @Test(timeout = 15000)
    fun twoStreamsOnOneConnection() {
        val args = InstrumentationRegistry.getArguments()
        assumeTrue(args.containsKey("quicPort"))
        probeQuic(
            "10.0.2.2",
            checkNotNull(args.getString("quicPort")).toInt(),
            checkNotNull(args.getString("quicCert")),
            checkNotNull(args.getString("quicKey")),
        )
    }
}
