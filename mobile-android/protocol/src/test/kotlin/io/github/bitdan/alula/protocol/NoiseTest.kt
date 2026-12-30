package io.github.bitdan.alula.protocol

import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class NoiseTest {
    private val vector = Examples.read("noise").fields()
    private val app = keyPair("app", "private")
    private val computer = keyPair("computer", "private")

    private fun field(side: String, name: String) = vector[side].fields()[name].text()

    private fun keyPair(side: String, name: String) = KeyPair.from(hex(field(side, name)))

    private fun handshake() = Handshake(app, keyPair("app", "ephemeral_private"), computer.publicKey)

    private fun respond(handshake: Handshake) = Responder(computer, keyPair("computer", "ephemeral_private"), handshake.message)

    @Test
    fun reproducesKeysHandshakeAndEverySegment() {
        assertEquals(field("app", "public"), toHex(app.publicKey))
        assertEquals(field("computer", "public"), toHex(computer.publicKey))
        val handshake = handshake()
        val messages = vector["handshake"].list().map { it.text() }
        assertEquals(messages[0], toHex(handshake.message))
        val responder = respond(handshake)
        assertEquals(messages[1], toHex(responder.answer))
        assertArrayEquals(app.publicKey, responder.remotePublicKey)
        val transport = handshake.finish(hex(messages[1]))
        assertEquals(vector["handshake_hash"].text(), toHex(transport.handshakeHash))

        val examples = vector["messages"].list().map { it.fields() }
        assertTrue(examples.isNotEmpty())
        for (example in examples) {
            val isFromApp = example["from"].text() == "app"
            val sender = if (isFromApp) transport.sending else responder.transport.sending
            val receiver = if (isFromApp) responder.transport.receiving else transport.receiving
            val expected = example["segments"].list().map { it.text() }
            val opened = expected.map { receiver.decrypt(hex(it)) }
            val json = example["json"].text()
            assertEquals(json, String(opened.map { it.copyOfRange(1, it.size) }.reduce(ByteArray::plus)))
            val joiner = MessageJoiner()
            assertEquals(json(json), opened.map { joiner.add(it) }.last())
            val segments = splitMessage(json.toByteArray(), contentSize = opened[0].size - 1)
            assertEquals(expected, segments.map { toHex(sender.encrypt(it)) })
        }
    }

    @Test
    fun refusesAChangedOrShortenedHandshake() {
        val answer = respond(handshake()).answer
        for (index in listOf(0, 31, 32, 40, answer.size - 1)) {
            val changed = answer.copyOf().also { it[index] = (it[index].toInt() xor 1).toByte() }
            assertFails(ProtocolError.DecryptionFailed) { handshake().finish(changed) }
        }
        assertFails(ProtocolError.HandshakeFailed) { handshake().finish(answer.copyOf(answer.size - 1)) }
        assertFails(ProtocolError.HandshakeFailed) { handshake().finish(answer + 0) }
        assertFails(ProtocolError.HandshakeFailed) { handshake().finish(ByteArray(0)) }
        assertFails(ProtocolError.BadKey) { handshake().finish(ByteArray(answer.size)) }
    }

    @Test
    fun refusesAnotherComputerAndASecondAnswer() {
        val stranger = randomKeyPair()
        assertFails(ProtocolError.DecryptionFailed) { Responder(stranger, randomKeyPair(), handshake().message) }
        val toStranger = Handshake(app, randomKeyPair(), stranger.publicKey)
        assertFails(ProtocolError.DecryptionFailed) { toStranger.finish(respond(handshake()).answer) }
        val handshake = handshake()
        val answer = respond(handshake).answer
        handshake.finish(answer)
        assertFails(ProtocolError.HandshakeFailed) { handshake.finish(answer) }
    }

    @Test
    fun refusesChangedShortenedLongRepeatedAndReorderedMessages() {
        fun connect(): Pair<CipherState, CipherState> {
            val handshake = handshake()
            val responder = respond(handshake)
            return responder.transport.sending to handshake.finish(responder.answer).receiving
        }
        val content = byteArrayOf(0, 1, 2)

        for (index in 0 until content.size + TAG_LENGTH) {
            val (sending, receiving) = connect()
            val changed = sending.encrypt(content).also { it[index] = (it[index].toInt() xor 1).toByte() }
            assertFails(ProtocolError.DecryptionFailed) { receiving.decrypt(changed) }
        }
        for (length in 0 until content.size + TAG_LENGTH) {
            val (sending, receiving) = connect()
            assertFails(ProtocolError.DecryptionFailed) { receiving.decrypt(sending.encrypt(content).copyOf(length)) }
        }

        val (sending, receiving) = connect()
        val longest = ByteArray(MAX_NOISE_MESSAGE - TAG_LENGTH) { it.toByte() }
        val sealed = sending.encrypt(longest)
        assertEquals(MAX_NOISE_MESSAGE, sealed.size)
        assertArrayEquals(longest, receiving.decrypt(sealed))
        assertFails(ProtocolError.DecryptionFailed) { receiving.decrypt(sealed) }
        assertFails(ProtocolError.MessageTooLong) { sending.encrypt(longest + 0) }
        assertFails(ProtocolError.MessageTooLong) { receiving.decrypt(sealed + 0) }

        val (first, second) = connect().let { (sender, receiver) -> listOf(sender.encrypt(content), sender.encrypt(content)) to receiver }
        assertFails(ProtocolError.DecryptionFailed) { second.decrypt(first[1]) }
    }

    @Test
    fun refusesKeysThatAreNone() {
        assertFails(ProtocolError.BadKey) { KeyPair.from(ByteArray(31)) }
        assertFails(ProtocolError.BadKey) { Handshake(app, randomKeyPair(), ByteArray(33)) }
        assertFails(ProtocolError.BadKey) { Handshake(app, randomKeyPair(), ByteArray(32)) }
    }
}
