package io.github.bitdan.alula.connection

import io.github.bitdan.alula.protocol.ComputerMessage
import io.github.bitdan.alula.protocol.FileSegment
import io.github.bitdan.alula.protocol.KeyPair
import io.github.bitdan.alula.protocol.MAX_SEGMENT_CONTENT
import io.github.bitdan.alula.protocol.Outcome
import io.github.bitdan.alula.protocol.RemoteOperation
import io.github.bitdan.alula.protocol.TransferItem
import io.github.bitdan.alula.protocol.decodeHave
import io.github.bitdan.alula.protocol.writeContent
import io.github.bitdan.alula.protocol.writeHave

/** What is sent, read piece by piece. */
public interface FileReader {
    /** Exactly [length] bytes. Null when they cannot be read. */
    public fun read(at: Long, length: Int): ByteArray?

    public fun close()
}

/** What is received, added to what is already there. */
public interface FileWriter {
    /** False when it could not be written. */
    public fun append(data: ByteArray): Boolean

    public fun close()
}

public sealed interface MoveEnd {
    /** All of it is here. Nobody has checked it yet. */
    public data object Received : MoveEnd

    /** The computer says what became of it. */
    public data class Settled(val item: TransferItem) : MoveEnd

    /** The computer does not know it, or not as something to move now. */
    public data object Refused : MoveEnd

    /** It could not be read, or not be written, on this device. */
    public data object DeviceFailed : MoveEnd

    /** The connection broke. It goes on where it stopped. */
    public data object Interrupted : MoveEnd
}

/** The computer hangs up after 45 seconds without a word. */
private const val PING_EVERY = 15_000L

/** The computer may first have to read again what it already has, and that can be a lot. */
private const val SILENT_AFTER = 60_000L

/** Many small files follow each other, and each new connection takes some round trips. */
private const val IDLE_AFTER = 20_000L

/** The computer wants to hear at least every 512 KiB. */
private const val TELL_EVERY = 256L * 1024

/** Everything runs on one thread, so other things get their turn after this many pieces. */
private const val PIECES_AT_ONCE = 8

/** Moves the content of one file at a time, on a connection of its own. It is opened when needed. */
public class FileMover(private val computerKey: ByteArray, private val device: KeyPair, private val tools: ConnectionTools) {
    private class Job(
        val item: String,
        val size: Long,
        val window: Long,
        val reader: FileReader?,
        val writer: FileWriter?,
        var at: Long,
        val onProgress: (Long) -> Unit,
        val onEnd: (MoveEnd) -> Unit,
    ) {
        val request get() = if (reader != null) RemoteOperation.TransferPut(item) else RemoteOperation.TransferGet(item, at)

        /** What the receiver has said it has, or what the computer was told. */
        var told = at
        var isAccepted = false
        val isComplete get() = isAccepted && at == size

        /** More pieces are already on their way to being sent. */
        var isFilling = false
    }

    private var job: Job? = null

    /** The request that [job] waits for. */
    private var asked: String? = null
    private var attempt: Cancellable? = null
    private var channel: Channel? = null
    private var timer: Cancellable? = null
    private var heardAt = 0L
    private var idleSince = 0L

    public val isMoving: Boolean get() = job != null

    /** The computer says where to begin. [onEnd] is called once, unless cancelled. */
    public fun send(
        address: String,
        item: String,
        size: Long,
        window: Long,
        reader: FileReader,
        onProgress: (have: Long) -> Unit,
        onEnd: (MoveEnd) -> Unit,
    ): Unit = start(address, Job(item, size, window, reader, null, 0, onProgress, onEnd))

    /** [at] is how much of it is already here. */
    public fun receive(
        address: String,
        item: String,
        size: Long,
        at: Long,
        writer: FileWriter,
        onProgress: (have: Long) -> Unit,
        onEnd: (MoveEnd) -> Unit,
    ): Unit = start(address, Job(item, size, 0, null, writer, at, onProgress, onEnd))

    /** Forgets the file without calling anyone. */
    public fun cancel() {
        val job = job ?: return
        // Otherwise the content would go on, or be missed.
        leave(job)
        if (!job.isComplete) hangUp()
    }

    public fun close() {
        job?.let(::leave)
        hangUp()
    }

    private fun start(address: String, job: Job) {
        cancel()
        this.job = job
        val channel = channel
        if (channel != null && channel.address == address) return ask()
        hangUp()
        attempt = Attempt(address, computerKey, device, tools, isForFiles = true) { _, opened ->
            attempt = null
            if (opened == null) return@Attempt end(MoveEnd.Interrupted)
            adopt(opened)
            ask()
        }.let { Cancellable(it::cancel) }
    }

    private fun adopt(channel: Channel) {
        this.channel = channel
        heardAt = tools.uptime()
        channel.listen(object : ChannelEvents {
            override fun active() {
                heardAt = tools.uptime()
            }

            override fun received(message: ComputerMessage) = receive(message)

            override fun received(segment: FileSegment) = receive(segment)

            override fun closed() {
                if (this@FileMover.channel !== channel) return
                this@FileMover.channel = null
                timer?.cancel()
                end(MoveEnd.Interrupted)
            }
        })
        watch()
    }

    /** Says that this side is there, and finds out when the other one is not. */
    private fun watch() {
        timer?.cancel()
        timer = tools.after(PING_EVERY) {
            val now = tools.uptime()
            val isIdle = job == null && now - idleSince >= IDLE_AFTER
            if (isIdle || now - heardAt >= SILENT_AFTER) return@after hangUp(MoveEnd.Interrupted)
            channel?.send(tools.createId(), RemoteOperation.Ping())
            watch()
        }
    }

    private fun ask() {
        val job = job ?: return
        val id = tools.createId()
        asked = id
        channel?.send(id, job.request)
    }

    private fun receive(message: ComputerMessage) {
        val job = job
        when (message) {
            is ComputerMessage.Response -> {
                if (job == null || message.id != asked) return
                asked = null
                when (val outcome = message.outcome) {
                    is Outcome.Success -> accepted(job, decodeHave(outcome.data))
                    is Outcome.Failure -> end(MoveEnd.Refused)
                }
            }
            is ComputerMessage.Transfers -> {
                val item = message.items.find { it.id == job?.item && it.state.isOver } ?: return
                // Content may still be on its way, one way or the other.
                if (job != null && job.isComplete) end(MoveEnd.Settled(item)) else hangUp(MoveEnd.Settled(item))
            }
            is ComputerMessage.Bye -> hangUp(MoveEnd.Interrupted)
            else -> Unit
        }
    }

    private fun accepted(job: Job, have: Long) {
        if (have !in 0..job.size || job.writer != null && have != job.at) return hangUp(MoveEnd.Interrupted)
        job.isAccepted = true
        job.at = have
        job.told = have
        job.onProgress(have)
        if (job.reader != null) fill(job) else if (have == job.size) end(MoveEnd.Received)
    }

    private fun receive(segment: FileSegment) {
        val job = job ?: return
        when (segment) {
            is FileSegment.Have -> {
                if (job.reader == null || segment.count !in job.told..job.at) return
                job.told = segment.count
                job.onProgress(segment.count)
                if (!job.isFilling) fill(job)
            }
            is FileSegment.Content -> {
                val writer = job.writer ?: return
                if (!job.isAccepted || job.at + segment.data.size > job.size) return hangUp(MoveEnd.Interrupted)
                if (!writer.append(segment.data)) return hangUp(MoveEnd.DeviceFailed)
                job.at += segment.data.size
                if (job.at < job.size && job.at - job.told < TELL_EVERY) return
                job.told = job.at
                channel?.send(writeHave(job.at))
                job.onProgress(job.at)
                if (job.at == job.size) end(MoveEnd.Received)
            }
        }
    }

    /** As much as the computer lets on its way. */
    private fun fill(job: Job) {
        job.isFilling = false
        val reader = job.reader ?: return
        repeat(PIECES_AT_ONCE) {
            val length = minOf(MAX_SEGMENT_CONTENT.toLong(), job.size - job.at, job.window - (job.at - job.told)).toInt()
            if (length <= 0) return
            val data = reader.read(job.at, length) ?: return hangUp(MoveEnd.DeviceFailed)
            channel?.send(writeContent(data))
            job.at += length
        }
        job.isFilling = true
        tools.after(0) { if (this.job === job) fill(job) }
    }

    private fun end(how: MoveEnd) {
        val job = job ?: return
        leave(job)
        job.onEnd(how)
    }

    private fun leave(job: Job) {
        this.job = null
        asked = null
        idleSince = tools.uptime()
        job.reader?.close()
        job.writer?.close()
    }

    /** The connection is gone by the time that anyone hears of [how]. */
    private fun hangUp(how: MoveEnd? = null) {
        timer?.cancel()
        val attempt = attempt
        val channel = channel
        this.attempt = null
        this.channel = null
        attempt?.cancel()
        channel?.close()
        if (how != null) end(how)
    }
}
