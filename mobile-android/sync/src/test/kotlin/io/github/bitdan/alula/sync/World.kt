package io.github.bitdan.alula.sync

import io.github.bitdan.alula.connection.Cancellable
import io.github.bitdan.alula.connection.CloseReason
import io.github.bitdan.alula.connection.ConnectionTools
import io.github.bitdan.alula.connection.Socket
import io.github.bitdan.alula.connection.SocketEvents
import io.github.bitdan.alula.connection.FileReader
import io.github.bitdan.alula.connection.FileWriter
import io.github.bitdan.alula.protocol.FileSegment
import io.github.bitdan.alula.protocol.KeyPair
import io.github.bitdan.alula.protocol.MessageJoiner
import io.github.bitdan.alula.protocol.Responder
import io.github.bitdan.alula.protocol.TransferLoss
import io.github.bitdan.alula.protocol.readFileSegment
import io.github.bitdan.alula.protocol.splitMessage
import java.security.MessageDigest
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
    var wallShift = 0L
    private var counter = 0
    private val tasks = mutableListOf<Task>()

    val computerKeys: KeyPair = KeyPair.from(random(32))
    private val strangerKeys = KeyPair.from(random(32))
    val hosts = mutableMapOf<String, HostState>()

    /** Those that got through the handshake with the real computer, the newest last. */
    val connections = mutableListOf<Connection>()
    val opened = mutableListOf<String>()
    var onRequest: (Connection, JsonElement) -> Unit = { _, _ -> }

    /** The content of files, and how much of it has arrived. */
    var onSegment: (Connection, FileSegment) -> Unit = { _, _ -> }

    inner class Connection(private val address: String, val isForFiles: Boolean, private val app: App, private val events: SocketEvents) : Socket {
        private var isOpen = true

        /** The computer has hung up, and hears nothing more. */
        private var isCut = false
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
            if (isOpen && !isCut && host != HostState.Silent) receive(data)
        }

        private fun receive(data: ByteArray) {
            val known = transport
            if (known != null) {
                val segment = known.receiving.decrypt(data)
                val part = if (isForFiles && joiner.isEmpty) readFileSegment(segment) else null
                if (part != null) return onSegment(this, part)
                joiner.add(segment)?.let { onRequest(this, it) }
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

        fun sendSegment(segment: ByteArray) = deliver(checkNotNull(transport).sending.encrypt(segment))

        private fun deliver(data: ByteArray) = soon {
            if (isOpen && host != HostState.Silent) app.whenRunning { events.received(data) }
        }

        /** What was sent before still arrives. */
        fun cut(reason: CloseReason = CloseReason.Ended) {
            isCut = true
            soon {
                if (isOpen) end = reason
                close()
            }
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
            val isForFiles = url.endsWith("/v3/files")
            val address = url.removePrefix("ws://").removeSuffix(if (isForFiles) "/v3/files" else "/v3")
            if (!isForFiles) opened += address
            return Connection(address, isForFiles, this, events).also { it.open() }
        }

        override fun randomBytes(length: Int): ByteArray = random(length)

        override fun createId(): String = "id-${++counter}"

        override fun after(delay: Long, run: () -> Unit): Cancellable = later(delay) { whenRunning(run) }

        override fun uptime(): Long = time

        override fun now(): Long = 1_798_000_000_000 + time + wallShift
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
    var diskFull = false
    val stores = mutableMapOf<String?, MutableMap<String, ByteArray>>()

    /** By computer. */
    val fileStores = mutableMapOf<String, MemoryFiles>()

    override fun loadDevice(): KeyPair = device

    override fun files(computer: String): FileStore = fileStores.getOrPut(computer) { MemoryFiles() }

    override fun open(computer: String?): Store = object : Store {
        private val files get() = stores.getOrPut(computer) { mutableMapOf() }

        override fun read(name: String) = files[name]

        override fun write(name: String, data: ByteArray) {
            if (!diskFull) files[name] = data
        }

        override fun remove(name: String) {
            files.remove(name)
        }

        override fun destroy() {
            stores.remove(computer)
        }
    }
}

class Bytes(val data: ByteArray) : FileSource

fun sha256(data: ByteArray): String = MessageDigest.getInstance("SHA-256").digest(data).joinToString("") { "%02x".format(it) }

/** What takes time on a device waits here until a test calls [settle]. */
class MemoryFiles : FileStore {
    private val thumbnails = mutableSetOf<String>()

    override fun incomingPath(item: String): String = "part/$item"

    override fun sentPreview(item: String): String? = if (item in thumbnails) "preview/$item.jpg" else null

    val copies = mutableMapOf<String, ByteArray>()
    val parts = mutableMapOf<String, ByteArray>()

    /** By place. */
    val kept = mutableMapOf<String, ByteArray>()
    private val waiting = ArrayDeque<() -> Unit>()
    var space = Long.MAX_VALUE
    var canWrite = true

    fun settle() {
        while (waiting.isNotEmpty()) waiting.removeFirst()()
    }

    override fun take(item: String, source: FileSource, most: Long, name: String, onEnd: (Taken) -> Unit) {
        waiting += {
            val data = (source as Bytes).data
            if (data.size > most) {
                onEnd(Taken.Lost(TransferLoss.TooLarge))
            } else {
                if (name.endsWith(".jpg")) thumbnails += item
                copies[item] = data
                onEnd(Taken.Ready(data.size.toLong(), sha256(data)))
            }
        }
    }

    override fun sourceOf(text: String): FileSource = Bytes(text.toByteArray())

    override fun reader(item: String): FileReader? = if (item !in copies) null else object : FileReader {
        override fun read(at: Long, length: Int) = copies[item]?.copyOfRange(at.toInt(), at.toInt() + length)

        override fun close() = Unit
    }

    override fun have(item: String): Long = parts[item]?.size?.toLong() ?: 0

    override fun writer(item: String): FileWriter? {
        if (!canWrite) return null
        parts.getOrPut(item) { ByteArray(0) }
        return object : FileWriter {
            override fun append(data: ByteArray): Boolean {
                if (canWrite) parts[item] = parts.getValue(item) + data
                return canWrite
            }

            override fun close() = Unit
        }
    }

    override fun hasSpace(item: String, size: Long): Boolean = size - have(item) <= space

    override fun keep(item: String, name: String, sha256: String, onEnd: (Kept) -> Unit) {
        waiting += {
            val data = parts.remove(item) ?: ByteArray(0)
            if (io.github.bitdan.alula.sync.sha256(data) != sha256) {
                onEnd(Kept.Lost(TransferLoss.Mismatch))
            } else {
                kept[name] = data
                onEnd(Kept.At(name))
            }
        }
    }

    override fun drop(item: String, keepPreview: Boolean) {
        if (!keepPreview) thumbnails -= item
        copies -= item
        parts -= item
    }

    override fun keepOnly(items: Set<String>, previews: Set<String>) {
        thumbnails.retainAll(items + previews)
        copies.keys.retainAll(items)
        parts.keys.retainAll(items)
    }

    override fun destroy() {
        thumbnails.clear()
        copies.clear()
        parts.clear()
    }
}
