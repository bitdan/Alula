package io.github.bitdan.alula.connection

import io.github.bitdan.alula.protocol.ComputerMessage
import io.github.bitdan.alula.protocol.FileSegment
import io.github.bitdan.alula.protocol.KeyPair
import io.github.bitdan.alula.protocol.MAX_PICTURE_BYTES
import io.github.bitdan.alula.protocol.Outcome
import io.github.bitdan.alula.protocol.PictureAnswer
import io.github.bitdan.alula.protocol.PictureLoss
import io.github.bitdan.alula.protocol.PictureSize
import io.github.bitdan.alula.protocol.RemoteOperation
import io.github.bitdan.alula.protocol.decodePictureAnswer
import io.github.bitdan.alula.protocol.writeHave

public sealed interface FetchEnd {
    /** Not a data class: it holds a whole picture. */
    public class Fetched(public val data: ByteArray) : FetchEnd

    public data class Missing(val why: PictureLoss) : FetchEnd

    /** The conversation is another one by now, or has no such picture. */
    public data object Refused : FetchEnd

    public data object Interrupted : FetchEnd
}

/** The computer hangs up after 45 seconds without a word. */
private const val PING_EVERY = 15_000L
private const val SILENT_AFTER = 30_000L

/** Whoever scrolls on soon wants more pictures, and each new connection takes some round trips. */
private const val IDLE_AFTER = 20_000L

/** The computer wants to hear at least every 512 KiB. */
private const val TELL_EVERY = 256L * 1024

/** Asked for at once. The next one then follows without a round trip in between. */
private const val IN_FLIGHT = 4

/** Gets the pictures of conversations, on a connection of its own. It is opened when needed. */
public class PictureFetcher(private val computerKey: ByteArray, private val device: KeyPair, private val tools: ConnectionTools) {
    private class Job(val ask: RemoteOperation.MediaGet, val progress: (Int) -> Unit, val onEnd: (FetchEnd) -> Unit) {
        var id = ""
        var data: ByteArray? = null
        var have = 0
        var percent = -1

        fun report() {
            if (ask.size != PictureSize.Full) return
            val total = data?.size ?: return
            val next = minOf(99, (100L * have / total).toInt())
            if (next != percent) {
                percent = next
                progress(next)
            }
        }
    }

    private var address = ""
    private val waiting = ArrayDeque<Job>()

    /** The computer answers these in this order, one whole picture after another. */
    private val asked = ArrayDeque<Job>()
    private var attempt: Cancellable? = null
    private var channel: Channel? = null
    private var timer: Cancellable? = null
    private var heardAt = 0L
    private var idleSince = 0L

    /** On this connection, of all pictures together. */
    private var received = 0L
    private var told = 0L

    /** [onEnd] is called once, unless [close] comes first. */
    public fun fetch(address: String, ask: RemoteOperation.MediaGet, progress: (Int) -> Unit = {}, onEnd: (FetchEnd) -> Unit) {
        val job = Job(ask, progress, onEnd)
        // The user looks at this one, while the others are only on the screen.
        if (ask.size == PictureSize.Full) waiting.addFirst(job) else waiting.addLast(job)
        if (address != this.address) hangUp()
        this.address = address
        work()
    }

    /** Forgets everything without calling anyone. */
    public fun close() {
        waiting.clear()
        asked.clear()
        hangUp()
    }

    private fun work() {
        val channel = channel
        if (channel == null) {
            if (attempt == null && waiting.isNotEmpty()) connect()
            return
        }
        while (asked.size < IN_FLIGHT) {
            val job = waiting.removeFirstOrNull() ?: return
            job.id = tools.createId()
            asked.addLast(job)
            channel.send(job.id, job.ask)
        }
    }

    private fun connect() {
        attempt = Attempt(address, computerKey, device, tools, isForFiles = true) { _, opened ->
            attempt = null
            if (opened == null) return@Attempt endAll()
            adopt(opened)
            work()
        }.let { Cancellable(it::cancel) }
    }

    private fun adopt(channel: Channel) {
        this.channel = channel
        received = 0
        told = 0
        heardAt = tools.uptime()
        idleSince = heardAt
        channel.listen(object : ChannelEvents {
            override fun active() {
                heardAt = tools.uptime()
            }

            override fun received(message: ComputerMessage) = receive(message)

            override fun received(segment: FileSegment) = receive(segment)

            override fun closed() {
                if (this@PictureFetcher.channel !== channel) return
                hangUp()
                endAll()
            }
        })
        watch()
    }

    private fun watch() {
        timer?.cancel()
        timer = tools.after(PING_EVERY) {
            val now = tools.uptime()
            val isIdle = asked.isEmpty() && now - idleSince >= IDLE_AFTER
            if (isIdle) return@after hangUp()
            if (now - heardAt >= SILENT_AFTER) return@after giveUp()
            channel?.send(tools.createId(), RemoteOperation.Ping())
            watch()
        }
    }

    private fun receive(message: ComputerMessage) {
        when (message) {
            is ComputerMessage.Response -> {
                val job = asked.firstOrNull() ?: return
                // Also the answer to a ping.
                if (message.id != job.id || job.data != null) return
                when (val outcome = message.outcome) {
                    is Outcome.Success -> answered(job, decodePictureAnswer(outcome.data))
                    is Outcome.Failure -> end(job, FetchEnd.Refused)
                }
            }
            is ComputerMessage.Bye -> giveUp()
            else -> Unit
        }
    }

    private fun answered(job: Job, answer: PictureAnswer) {
        when (answer) {
            is PictureAnswer.Missing -> end(job, FetchEnd.Missing(answer.why))
            is PictureAnswer.Follows -> {
                if (answer.bytes in 1..MAX_PICTURE_BYTES) {
                    job.data = ByteArray(answer.bytes.toInt())
                    job.report()
                    return
                }
                // What follows cannot be skipped.
                end(job, FetchEnd.Missing(PictureLoss.Broken))
                giveUp()
            }
        }
    }

    private fun receive(segment: FileSegment) {
        val content = segment as? FileSegment.Content ?: return
        val job = asked.firstOrNull() ?: return giveUp()
        val data = job.data ?: return giveUp()
        if (content.data.size > data.size - job.have) return giveUp()
        content.data.copyInto(data, job.have)
        job.have += content.data.size
        job.report()
        received += content.data.size
        if (received - told >= TELL_EVERY) {
            told = received
            channel?.send(writeHave(received))
        }
        if (job.have == data.size) end(job, FetchEnd.Fetched(data))
    }

    private fun end(job: Job, how: FetchEnd) {
        asked.remove(job)
        idleSince = tools.uptime()
        job.onEnd(how)
        work()
    }

    private fun giveUp() {
        hangUp()
        endAll()
    }

    private fun endAll() {
        val left = asked + waiting
        asked.clear()
        waiting.clear()
        left.forEach { it.onEnd(FetchEnd.Interrupted) }
    }

    private fun hangUp() {
        timer?.cancel()
        val attempt = attempt
        val channel = channel
        this.attempt = null
        this.channel = null
        // Asked again on the next connection.
        while (asked.isNotEmpty()) waiting.addFirst(asked.removeLast().apply { data = null; have = 0 })
        attempt?.cancel()
        channel?.close()
    }
}
