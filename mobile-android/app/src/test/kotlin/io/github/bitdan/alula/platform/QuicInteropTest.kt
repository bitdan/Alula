package io.github.bitdan.alula.platform

import org.junit.Assume.assumeTrue
import org.junit.Test

class QuicInteropTest {
    @Test(timeout = 15000)
    fun twoStreamsOnOneConnection() {
        val port = System.getenv("ALULA_QUIC_PORT")
        assumeTrue(port != null)
        probeQuic(
            "localhost",
            checkNotNull(port).toInt(),
            checkNotNull(System.getenv("ALULA_QUIC_CERT")),
            checkNotNull(System.getenv("ALULA_QUIC_KEY")),
        )
    }
}
