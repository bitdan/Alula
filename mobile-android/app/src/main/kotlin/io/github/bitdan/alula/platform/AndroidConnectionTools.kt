package io.github.bitdan.alula.platform

import android.os.SystemClock
import android.system.ErrnoException
import android.system.OsConstants
import io.github.bitdan.alula.connection.Cancellable
import io.github.bitdan.alula.connection.CloseReason
import io.github.bitdan.alula.connection.ConnectionTools
import io.github.bitdan.alula.connection.Socket
import io.github.bitdan.alula.connection.SocketEvents
import io.github.bitdan.alula.connection.WebSocketTransport
import java.net.ConnectException
import java.net.NoRouteToHostException
import java.net.SocketTimeoutException
import java.net.UnknownHostException
import java.net.UnknownServiceException
import java.security.SecureRandom
import java.util.UUID
import java.util.concurrent.TimeUnit
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString

private const val NORMAL_CLOSE = 1000

/** Brings the network and the clock to the logic thread. */
class AndroidConnectionTools(private val thread: LogicThread, private val timers: Timers) : ConnectionTools, WebSocketTransport {
    private val random = SecureRandom()

    // The logic has its own limits for connecting and for silence.
    private val client = OkHttpClient.Builder()
        .connectTimeout(10, TimeUnit.SECONDS)
        .readTimeout(0, TimeUnit.SECONDS)
        .build()

    override fun openSocket(url: String, events: SocketEvents): Socket {
        val request = try {
            Request.Builder().url(url).build()
        } catch (_: IllegalArgumentException) {
            // Some IPv6 addresses cannot be written in a URL. The others are tried all the same.
            thread.post { events.closed(CloseReason.Unreached) }
            return NoSocket
        }
        val listener = Listener(events)
        return OpenSocket(client.newWebSocket(request, listener), listener)
    }

    override fun randomBytes(length: Int): ByteArray = ByteArray(length).also(random::nextBytes)

    override fun createId(): String = UUID.randomUUID().toString()

    override fun after(delay: Long, run: () -> Unit): Cancellable = Cancellable(timers.set(delay, run))

    override fun uptime(): Long = SystemClock.elapsedRealtime()

    override fun now(): Long = System.currentTimeMillis()

    private inner class Listener(private val events: SocketEvents) : WebSocketListener() {
        @Volatile
        var isOpen = false
            private set

        override fun onOpen(webSocket: WebSocket, response: Response) {
            isOpen = true
            thread.post(events::opened)
        }

        override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
            val data = bytes.toByteArray()
            thread.post { events.received(data) }
        }

        override fun onMessage(webSocket: WebSocket, text: String) = thread.post { events.received(null) }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
            webSocket.close(NORMAL_CLOSE, null)
            thread.post { events.closed(CloseReason.Ended) }
        }

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
            val reason = if (response != null) CloseReason.NoWebSocket else reasonOf(t)
            thread.post { events.closed(reason) }
        }
    }

    private class OpenSocket(private val socket: WebSocket, private val listener: Listener) : Socket {
        override fun send(data: ByteArray) {
            socket.send(data.toByteString())
        }

        // What was sent before still goes out. A socket that is not open yet would go on trying.
        override fun close() {
            if (listener.isOpen) socket.close(NORMAL_CLOSE, null) else socket.cancel()
        }
    }

    /** Only connecting itself fails with one of these exceptions. */
    private fun reasonOf(failure: Throwable): CloseReason = when (failure) {
        is ConnectException -> {
            // The system uses this exception for more than its name says.
            val errno = generateSequence<Throwable>(failure) { it.cause }.filterIsInstance<ErrnoException>().firstOrNull()?.errno
            if (errno == OsConstants.ECONNREFUSED) CloseReason.Refused else CloseReason.Unreached
        }
        is SocketTimeoutException, is NoRouteToHostException, is UnknownHostException, is UnknownServiceException -> CloseReason.Unreached
        else -> CloseReason.Ended
    }

    private object NoSocket : Socket {
        override fun send(data: ByteArray) = Unit

        override fun close() = Unit
    }
}
