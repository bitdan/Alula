package io.github.bitdan.alula.platform

import io.github.bitdan.alula.connection.ChannelKind
import io.github.bitdan.alula.protocol.Handshake
import io.github.bitdan.alula.protocol.KeyPair
import java.nio.ByteBuffer
import java.security.SecureRandom
import java.util.Base64
import org.junit.Assert.assertArrayEquals

internal fun probeQuic(host: String, port: Int, certificate: String, publicKey: String) {
    val random = SecureRandom()
    fun key() = KeyPair.from(ByteArray(32).also(random::nextBytes))
    val phone = key()
    val desktop = Base64.getDecoder().decode(publicKey)
    QuinnProbe.connect(host, port, Base64.getDecoder().decode(certificate))
    try {
        for (kind in ChannelKind.entries) {
            QuinnProbe.open()
            val handshake = Handshake(phone, key(), desktop)
            val transport = handshake.finish(QuinnProbe.exchange(handshake.message, kind.tag))
            val chat = byteArrayOf(0) + "{}".encodeToByteArray()
            val file = byteArrayOf(2) + ByteArray(65518) { 1 }
            val body = if (kind == ChannelKind.Chat) chat else file
            val received = transport.receiving.decrypt(QuinnProbe.exchange(transport.sending.encrypt(body)))
            val ack = ByteBuffer.allocate(9).put(3.toByte()).putLong(65518L).array()
            assertArrayEquals(if (kind == ChannelKind.Chat) chat else ack, received)
        }
    } finally {
        QuinnProbe.close()
    }
}
