package io.github.bitdan.alula.platform

import io.github.bitdan.alula.connection.ChannelKind
import io.github.bitdan.alula.connection.QuicFrame
import io.github.bitdan.alula.protocol.Handshake
import io.github.bitdan.alula.protocol.KeyPair
import java.io.DataInputStream
import java.nio.ByteBuffer
import java.security.SecureRandom
import java.io.DataOutputStream
import java.security.KeyStore
import java.security.cert.CertificateFactory
import java.time.Duration
import java.util.Base64
import org.junit.Assert.assertArrayEquals
import tech.kwik.core.QuicClientConnection

internal fun probeQuic(host: String, port: Int, certificate: String, publicKey: String) {
    val random = SecureRandom()
    fun key() = KeyPair.from(ByteArray(32).also(random::nextBytes))
    val phone = key()
    val desktop = Base64.getDecoder().decode(publicKey)
    val der = Base64.getDecoder().decode(certificate)
    val roots = KeyStore.getInstance(KeyStore.getDefaultType()).apply {
        load(null, null)
        setCertificateEntry("probe", CertificateFactory.getInstance("X.509").generateCertificate(der.inputStream()))
    }
    val connection = QuicClientConnection.newBuilder()
        // Kwik checks DNS SANs. Keep the TLS name separate from the emulator's route to the host.
        .host("localhost").proxy(host).port(port).preferIPv4()
        .applicationProtocol("alula-remote-probe/1")
        .customTrustStore(roots).connectTimeout(Duration.ofSeconds(5)).build()
    try {
        connection.connect()
        for (kind in ChannelKind.entries) {
            val stream = connection.createStream(true)
            val output = DataOutputStream(stream.outputStream)
            output.writeByte(kind.tag.toInt())
            val input = DataInputStream(stream.inputStream)
            val handshake = Handshake(phone, key(), desktop)
            QuicFrame.write(output, handshake.message)
            val transport = handshake.finish(QuicFrame.read(input))
            val chat = byteArrayOf(0) + "{}".encodeToByteArray()
            val file = byteArrayOf(2) + ByteArray(65518) { 1 }
            val body = if (kind == ChannelKind.Chat) chat else file
            QuicFrame.write(output, transport.sending.encrypt(body))
            output.close()
            val received = transport.receiving.decrypt(QuicFrame.read(input))
            val ack = ByteBuffer.allocate(9).put(3.toByte()).putLong(65518L).array()
            assertArrayEquals(if (kind == ChannelKind.Chat) chat else ack, received)
        }
    } finally {
        connection.closeAndWait(Duration.ofSeconds(2))
    }
}
