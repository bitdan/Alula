package io.github.bitdan.alula.sync

import io.github.bitdan.alula.connection.Cancellable
import io.github.bitdan.alula.connection.CloseReason
import io.github.bitdan.alula.connection.ConnectionTools
import io.github.bitdan.alula.connection.Socket
import io.github.bitdan.alula.connection.SocketEvents
import io.github.bitdan.alula.protocol.KeyPair
import io.github.bitdan.alula.protocol.MessageJoiner
import io.github.bitdan.alula.protocol.Responder
import io.github.bitdan.alula.protocol.splitMessage
import java.security.SecureRandom
import kotlinx.serialization.json.JsonElement

// Everything outside the logic, without a network, a disk or a clock. What is sent arrives at once, and
// time only moves when a test says so.

fun random(length: Int): ByteArray = ByteArray(length).also { SecureRandom().nextBytes(it) }

class World {
    enum class HostState {
        Answering,

        /** Turns every connection down at once. */
        Refusing,

        /** Nothing comes back, and nobody is told: a sleeping computer. */
        Silent,

        /** Something else at this address, with another key. */
        Stranger,

        /** Something else that knows no WebSocket. */
        Web,

        /** Takes the connection and ends it at once, like a proxy app whose way is barred. */
        Dropping,

        /** The same after some seconds, like a proxy app that got no answer. */
        GivingUp,
    }

    private class Task(val at: Long, val number: Int, val run: () -> Unit)

    private var time = 0L
    private var counter = 0
    private val tasks = mutableListOf<Task>()

    val computerKeys: KeyPair = KeyPair.from(random(32))
    private val strangerKeys = KeyPair.from(random(32))
    val hosts = mutableMapOf<String, HostState>()

    /** Those that got through the handshake with the real computer, the newest last. */
    val connections = mutableListOf<Connection>()
    val opened = mutableListOf<String>()
    var onRequest: (Connection, JsonElement) -> Unit = { _, _ -> }

    inner class Connection(private val address: String, private val app: App, private val events: SocketEvents) : Socket {
        private var isOpen = true
        private var end = CloseReason.Ended
        private var transport: io.github.bitdan.alula.protocol.Transport? = null
        private val joiner = MessageJoiner()

        private val host get() = hosts[address] ?: HostState.Silent

        fun open() = soon {
            when (host) {
                HostState.Refusing -> cut(CloseReason.Refused)
                HostState.Web -> cut(CloseReason.NoWebSocket)
                HostState.Dropping -> cut()
                HostState.GivingUp -> later(5000) { cut() }
                HostState.Silent -> Unit
                else -> if (isOpen) app.whenRunning { events.opened() }
            }
        }

        override fun send(data: ByteArray) = soon {
            if (isOpen && host != HostState.Silent) receive(data)
        }

        private fun receive(data: ByteArray) {
            val known = transport
            if (known != null) {
                joiner.add(known.receiving.decrypt(data))?.let { onRequest(this, it) }
                return
            }
            val responder = try {
                Responder(if (host == HostState.Stranger) strangerKeys else computerKeys, KeyPair.from(random(32)), data)
            } catch (_: Exception) {
                return cut()
            }
            transport = responder.transport
            connections += this
            deliver(responder.answer)
        }

        fun send(message: JsonElement) {
            val sending = checkNotNull(transport).sending
            for (segment in splitMessage(message.toString().toByteArray())) deliver(sending.encrypt(segment))
        }

        private fun deliver(data: ByteArray) = soon {
            if (isOpen && host != HostState.Silent) app.whenRunning { events.received(data) }
        }

        /** What was sent before still arrives. */
        fun cut(reason: CloseReason = CloseReason.Ended) = soon {
            if (isOpen) end = reason
            close()
        }

        override fun close() {
            if (!isOpen) return
            isOpen = false
            connections -= this
            soon { app.whenRunning { events.closed(end) } }
        }
    }

    /** What one run of the app gets to see of the world. */
    inner class App : ConnectionTools {
        private var isRunning = true

        fun kill() {
            isRunning = false
            connections.toList().forEach { it.cut() }
        }

        fun whenRunning(action: () -> Unit) {
            if (isRunning) action()
        }

        override fun openSocket(url: String, events: SocketEvents): Socket {
            val address = url.removePrefix("ws://").removeSuffix("/v1")
            opened += address
            return Connection(address, this, events).also { it.open() }
        }

        override fun randomBytes(length: Int): ByteArray = random(length)

        override fun createId(): String = "id-${++counter}"

        override fun after(delay: Long, run: () -> Unit): Cancellable = later(delay) { whenRunning(run) }

        override fun uptime(): Long = time

        override fun now(): Long = 1_798_000_000_000 + time
    }

    private fun soon(run: () -> Unit) {
        later(0, run)
    }

    private fun later(delay: Long, run: () -> Unit): Cancellable {
        val task = Task(time + delay, ++counter, run)
        tasks += task
        return Cancellable { tasks -= task }
    }

    /** Runs what is due, and what that leads to, until [milliseconds] have passed. */
    fun pass(milliseconds: Long = 0) {
        val end = time + milliseconds
        while (true) {
            val next = tasks.filter { it.at <= end }.minWithOrNull(compareBy({ it.at }, { it.number })) ?: break
            tasks -= next
            time = maxOf(time, next.at)
            next.run()
        }
        time = end
    }
}

/** Files that outlive the app, like those of a device. */
class MemoryStorage : Storage {
    private val device = KeyPair.from(random(32))
    val stores = mutableMapOf<String?, MutableMap<String, ByteArray>>()

    override fun loadDevice(): KeyPair = device

    override fun open(computer: String?): Store = object : Store {
        private val files get() = stores.getOrPut(computer) { mutableMapOf() }

        override fun read(name: String) = files[name]

        override fun write(name: String, data: ByteArray) {
            files[name] = data
        }

        override fun remove(name: String) {
            files.remove(name)
        }

        override fun destroy() {
            stores.remove(computer)
        }
    }
}
