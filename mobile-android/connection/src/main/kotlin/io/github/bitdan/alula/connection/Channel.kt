package io.github.bitdan.alula.connection

import io.github.bitdan.alula.protocol.ComputerMessage
import io.github.bitdan.alula.protocol.FileSegment
import io.github.bitdan.alula.protocol.Handshake
import io.github.bitdan.alula.protocol.KeyPair
import io.github.bitdan.alula.protocol.MessageJoiner
import io.github.bitdan.alula.protocol.ProtocolException
import io.github.bitdan.alula.protocol.RemoteOperation
import io.github.bitdan.alula.protocol.RemoteWire
import io.github.bitdan.alula.protocol.Transport
import io.github.bitdan.alula.protocol.decodeMessages
import io.github.bitdan.alula.protocol.encodeRequest
import io.github.bitdan.alula.protocol.readFileSegment
import io.github.bitdan.alula.protocol.splitMessage

/** Covers opening the socket and the handshake. The computer gives up after 10 seconds. */
private const val HANDSHAKE_TIMEOUT = 8000L

internal interface ChannelEvents {
    /** Any data at all, before it is known to be a whole message. */
    fun active()

    fun received(message: ComputerMessage)

    /** Only on a connection for files. */
    fun received(segment: FileSegment) = Unit

    fun closed()
}

/** One encrypted connection. Once closed it stays closed. */
public class Channel internal constructor(
    /** The one it was opened with. */
    public val address: String,
    private val socket: Socket,
    private val transport: Transport,
    private val isForFiles: Boolean = false,
) {
    internal var batchLimit: Int = 1
    internal var protobufAppend: Boolean = false
    internal var zstd: Boolean = false
    private val joiner = MessageJoiner()
    private var events: ChannelEvents? = null

    public var isClosed: Boolean = false
        private set

    internal fun listen(events: ChannelEvents) {
        this.events = events
    }

    /** Throws before anything is sent when the request is too long. */
    internal fun send(id: String, operation: RemoteOperation) {
        val segments = splitMessage(encodeRequest(id, operation))
        if (isClosed) return
        for (segment in segments) socket.send(transport.sending.encrypt(segment))
    }

    internal fun send(segment: ByteArray) {
        if (!isClosed) socket.send(transport.sending.encrypt(segment))
    }

    internal fun receive(data: ByteArray?) {
        if (isClosed) return
        val messages = try {
            if (data == null) return close()
            val segment = transport.receiving.decrypt(data)
            val part = if (isForFiles && joiner.isEmpty) readFileSegment(segment) else null
            if (part != null) {
                events?.active()
                events?.received(part)
                return
            }
            val allowBatch = !isForFiles && joiner.isEmpty
            joiner.add(segment, !isForFiles && protobufAppend, !isForFiles && zstd)?.let { decodeMessages(it, allowBatch, batchLimit) ?: return close() }
        } catch (_: ProtocolException) {
            return close()
        }
        events?.active()
        messages?.forEach { if (!isClosed) events?.received(it) }
    }

    public fun close() {
        if (isClosed) return
        isClosed = true
        socket.close()
        events?.closed()
    }
}

/** One address, from opening the socket until it proved to be the computer. */
internal class Attempt(
    private val address: String,
    private val computerKey: ByteArray,
    private val device: KeyPair,
    private val tools: ConnectionTools,
    private val isForFiles: Boolean = false,
    private val onDone: (Attempt, Channel?) -> Unit,
) : SocketEvents {
    private var handshake: Handshake? = null
    private var channel: Channel? = null
    private var isOver = false
    private val started = tools.uptime()

    /** Set before [onDone] is called without a channel. */
    var failure = ProbeOutcome.Silent
        private set

    /** Milliseconds since the start. */
    val took: Long get() = tools.uptime() - started

    private val timeout = tools.after(HANDSHAKE_TIMEOUT) { fail(ProbeOutcome.Silent) }
    private val socket = tools.openSocket("ws://$address${if (isForFiles) RemoteWire.FILES_PATH else RemoteWire.PATH}", this)

    override fun opened() {
        if (isOver || handshake != null) return
        try {
            val first = Handshake(device, KeyPair.from(tools.randomBytes(32)), computerKey)
            handshake = first
            socket.send(first.message)
        } catch (_: ProtocolException) {
            fail(ProbeOutcome.Stranger)
        }
    }

    override fun received(data: ByteArray?) {
        channel?.let { return it.receive(data) }
        if (isOver) return
        val opened = try {
            data?.let { handshake?.finish(it) }
        } catch (_: ProtocolException) {
            null
        }
        if (opened == null) return fail(ProbeOutcome.Stranger)
        isOver = true
        timeout.cancel()
        channel = Channel(address, socket, opened, isForFiles).also { onDone(this, it) }
    }

    override fun closed(reason: CloseReason) {
        channel?.close() ?: fail(judge(reason, hasOpened = handshake != null, took))
    }

    /** Without telling anyone. */
    fun cancel() {
        if (isOver) return
        isOver = true
        timeout.cancel()
        socket.close()
    }

    private fun fail(why: ProbeOutcome) {
        if (isOver) return
        failure = why
        cancel()
        onDone(this, null)
    }
}

/**
 * Tries every address at once and keeps the first that proves to be the computer. [onResult] gets null
 * when none does. It is called once, and not at all after cancelling.
 */
internal fun raceChannels(
    addresses: List<String>,
    computerKey: ByteArray,
    device: KeyPair,
    tools: ConnectionTools,
    onResult: (Channel?) -> Unit,
): Cancellable {
    if (addresses.isEmpty()) return tools.after(0) { onResult(null) }
    val open = mutableSetOf<Attempt>()
    val done = { attempt: Attempt, channel: Channel? ->
        open.remove(attempt)
        if (channel != null) {
            open.forEach(Attempt::cancel)
            open.clear()
            onResult(channel)
        } else if (open.isEmpty()) {
            onResult(null)
        }
    }
    addresses.mapTo(open) { Attempt(it, computerKey, device, tools, onDone = done) }
    return Cancellable {
        open.forEach(Attempt::cancel)
        open.clear()
    }
}
