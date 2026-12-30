package io.github.bitdan.alula

import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.ComputerMessage
import io.github.bitdan.alula.protocol.Handshake
import io.github.bitdan.alula.protocol.Hello
import io.github.bitdan.alula.protocol.KeyPair
import io.github.bitdan.alula.protocol.MessageJoiner
import io.github.bitdan.alula.protocol.RemoteOperation
import io.github.bitdan.alula.protocol.RemoteWire
import io.github.bitdan.alula.protocol.Outcome
import io.github.bitdan.alula.protocol.Platform
import io.github.bitdan.alula.protocol.Transport
import io.github.bitdan.alula.protocol.decodeHello
import io.github.bitdan.alula.protocol.decodeMessage
import io.github.bitdan.alula.protocol.decodePaired
import io.github.bitdan.alula.protocol.encodeRequest
import io.github.bitdan.alula.protocol.parsePairingLink
import io.github.bitdan.alula.protocol.splitMessage
import java.security.SecureRandom
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.TimeUnit
import kotlinx.serialization.json.JsonElement
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString

/**
 * Pairs with the fake computer of mobile-tools/fakeComputer over a real socket and asks for its first
 * state. Only for tests: the real connection, with timeouts and several addresses, is another module.
 */
class FakeComputerSession(link: String) : WebSocketListener() {
    private val link = parsePairingLink(link)
    private val received = LinkedBlockingQueue<Result<ByteArray>>()
    private val joiner = MessageJoiner()

    /** Returns what pairing gave access to, and the state. */
    fun run(): Pair<Access, Hello> {
        val client = OkHttpClient()
        // The last address is 127.0.0.1, which also works on a device after `adb reverse`.
        val socket = client.newWebSocket(Request.Builder().url("ws://${link.addresses.last()}${RemoteWire.PATH}").build(), this)
        try {
            val handshake = Handshake(randomKeyPair(), randomKeyPair(), link.publicKey)
            socket.send(handshake.message.toByteString())
            val transport = handshake.finish(next())
            val access = decodePaired(ask(socket, transport, "1", RemoteOperation.Pair(link.secret, "Test", Platform.Android)))
            val hello = RemoteOperation.Hello(RemoteWire.VERSION, "0.1.0", link.addresses.last())
            return access to decodeHello(ask(socket, transport, "2", hello))
        } finally {
            socket.cancel()
            client.dispatcher.executorService.shutdown()
        }
    }

    private fun ask(socket: WebSocket, transport: Transport, id: String, operation: RemoteOperation): JsonElement? {
        for (segment in splitMessage(encodeRequest(id, operation))) socket.send(transport.sending.encrypt(segment).toByteString())
        while (true) {
            val message = joiner.add(transport.receiving.decrypt(next()))?.let(::decodeMessage)
            if (message !is ComputerMessage.Response || message.id != id) continue
            return when (val outcome = message.outcome) {
                is Outcome.Success -> outcome.data
                is Outcome.Failure -> error("${outcome.error}")
            }
        }
    }

    private fun next(): ByteArray = checkNotNull(received.poll(10, TimeUnit.SECONDS)) { "No answer" }.getOrThrow()

    private fun randomKeyPair() = KeyPair.from(ByteArray(32).also { SecureRandom().nextBytes(it) })

    override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
        received.add(Result.success(bytes.toByteArray()))
    }

    override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
        received.add(Result.failure(IllegalStateException("Closed: $code")))
    }

    override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
        received.add(Result.failure(t))
    }
}
