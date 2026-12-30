package io.github.bitdan.alula.connection

import io.github.bitdan.alula.protocol.ByeReason
import io.github.bitdan.alula.protocol.ComputerMessage
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.Hello
import io.github.bitdan.alula.protocol.KeyPair
import io.github.bitdan.alula.protocol.Outcome
import io.github.bitdan.alula.protocol.ProtocolException
import io.github.bitdan.alula.protocol.RemoteError
import io.github.bitdan.alula.protocol.RemoteOperation
import io.github.bitdan.alula.protocol.RemoteWire
import io.github.bitdan.alula.protocol.decodeHello
import kotlinx.serialization.json.JsonElement

private const val PROTOCOL_VERSION = RemoteWire.VERSION

public enum class LinkStatus {
    Connecting,
    Online,

    /** The connection broke a moment ago. */
    Reconnecting,

    /** This device has no network. */
    NoNetwork,

    /** There is a network, but no address of the computer answers. */
    Unreachable,

    /** The computer said goodbye: Alula was closed. */
    Quit,

    /** The computer said goodbye: remote control was switched off. */
    Disabled,

    // Final until the user or a return to the foreground tries again.
    Replaced,
    UpdateApp,
    UpdateComputer,

    /** Final. */
    Revoked,
}

private val RETRYING =
    setOf(LinkStatus.Connecting, LinkStatus.Reconnecting, LinkStatus.NoNetwork, LinkStatus.Unreachable, LinkStatus.Quit, LinkStatus.Disabled)

public sealed interface Reply {
    public data class Success(val data: JsonElement?) : Reply

    public data class Failure(val error: RemoteError) : Reply

    /** The connection ended before the answer came. The request may or may not have been carried out. */
    public data object Lost : Reply

    /** Nothing was sent. */
    public data object TooLong : Reply
}

public interface LinkEvents {
    /** Requests can be made from here on. [address] is the one that led to the computer. */
    public fun online(hello: Hello, address: String)

    public fun received(message: ComputerMessage)

    /** Everything but [LinkStatus.Online], which comes with a greeting. */
    public fun offline(status: LinkStatus)
}

public class LinkOptions(
    /** To begin with, see [Link.addresses]. */
    public val addresses: List<String>,
    public val computerKey: ByteArray,
    public val device: KeyPair,
    public val appVersion: String,
)

private val RETRY_DELAYS = listOf(500L, 1000L, 2000L, 4000L, 8000L)
private const val FAILURES_UNTIL_UNREACHABLE = 3
private const val PING_INTERVAL = 15_000L

/** Relayed connections were seen to take 1.5 s for an answer. */
private const val PING_TIMEOUT = 5000L

// In the background the device sleeps most of the time, and being woken costs battery.
private const val BACKGROUND_PING_INTERVAL = 300_000L
private const val BACKGROUND_PING_TIMEOUT = 30_000L
private val BACKGROUND_RETRY_DELAYS = RETRY_DELAYS + listOf(30_000L, 60_000L, 300_000L)

/** A connection that broke sooner than this counts as a failure, so it cannot cause a tight loop. */
private const val STABLE_AFTER = 5000L

/** Keeps one computer connected for as long as it is started. */
public class Link(private val options: LinkOptions, private val tools: ConnectionTools, private val events: LinkEvents) {
    /** All are tried the next time it connects. */
    public var addresses: List<String> = options.addresses

    private var status = LinkStatus.Connecting

    /** Why the computer was away the last time, until it is back. Trying again does not make that untrue. */
    private var reason: LinkStatus? = null
    private var channel: Channel? = null
    private var attempt: Cancellable? = null
    private class Pending(val sentAt: Long, val onReply: (Reply) -> Unit)

    private var waiting = LinkedHashMap<String, Pending>()
    private var pingBase = 0L
    private var retryTimer: Cancellable? = null
    private var pingTimer: Cancellable? = null
    private var pingDeadline: Cancellable? = null
    private var pingTimeout = PING_TIMEOUT
    private var failures = 0
    private var onlineSince: Long? = null
    private var isStarted = false
    private var isForeground = true

    /** Stays connected in the background. */
    private var isKeptAlive = false
    private var hasNetwork = true

    /** Would be connecting or waiting to, if the app were not asleep. */
    private var isPaused = false

    /** [channel] is a connection that pairing already opened. */
    public fun start(channel: Channel? = null) {
        if (isStarted) return
        isStarted = true
        if (channel != null && !channel.isClosed) greet(channel) else connect()
    }

    public fun stop() {
        isStarted = false
        disconnect()
    }

    public fun retryNow() {
        if (!isStarted || status == LinkStatus.Online || status == LinkStatus.Revoked) return
        failures = 0
        disconnect()
        if (!isAsleep) {
            if (!hasNetwork) changeStatus(LinkStatus.NoNetwork)
            else if (status != LinkStatus.Reconnecting) changeStatus(LinkStatus.Connecting)
        }
        connect()
    }

    /**
     * [keepAlive]: the system lets the app go on in the background, so the connection is kept up.
     * Without it nothing is tried again until the app is back: nobody would see the result.
     */
    public fun setForeground(isForeground: Boolean, keepAlive: Boolean = false) {
        val isKeptAlive = !isForeground && keepAlive
        if (this.isForeground == isForeground && this.isKeptAlive == isKeptAlive) return
        this.isForeground = isForeground
        this.isKeptAlive = isKeptAlive
        pingTimer?.cancel()
        if (isForeground) {
            if (status == LinkStatus.Online) ping(PING_TIMEOUT) else retryNow()
            return
        }
        stopPingDeadline()
        // Tells the computer at once: it would soon give up on a device that has gone quiet.
        if (!isKeptAlive) pauseRetrying()
        else if (status == LinkStatus.Online) ping(BACKGROUND_PING_TIMEOUT)
        else if (isPaused && status in RETRYING) connect()
    }

    /** Call on every change, also from one network to another: the connection may not have survived it. */
    public fun setNetwork(hasNetwork: Boolean) {
        this.hasNetwork = hasNetwork
        if (!isStarted) return
        if (status == LinkStatus.Online) {
            if (!isAsleep) ping(PING_TIMEOUT)
        } else if (hasNetwork) {
            if (!isAsleep) retryNow()
        } else if (status in RETRYING) {
            changeStatus(LinkStatus.NoNetwork)
        }
    }

    /** [onReply] is called once, and at once when nothing can be sent. */
    public fun request(operation: RemoteOperation, id: String = tools.createId(), onReply: (Reply) -> Unit = {}) {
        val channel = channel
        if (channel == null || channel.isClosed) return onReply(Reply.Lost)
        waiting[id] = Pending(tools.uptime(), onReply)
        try {
            channel.send(id, operation)
        } catch (_: ProtocolException) {
            waiting.remove(id)
            onReply(Reply.TooLong)
        }
    }

    /** In the background, and not allowed to go on there. */
    private val isAsleep get() = !isForeground && !isKeptAlive

    private fun pauseRetrying() {
        if (!isStarted || status !in RETRYING) return
        disconnect()
        isPaused = true
    }

    private fun connect() {
        retryTimer?.cancel()
        isPaused = isAsleep
        if (isPaused) return
        attempt = raceChannels(addresses, options.computerKey, options.device, tools) { channel ->
            attempt = null
            if (channel != null) greet(channel) else failed()
        }
    }

    private fun greet(channel: Channel) {
        this.channel = channel
        channel.listen(object : ChannelEvents {
            override fun active() = extendPingDeadline()

            override fun received(message: ComputerMessage) = receive(message)

            override fun closed() = lost(channel)
        })
        startPingDeadline(PING_TIMEOUT * 2)
        request(RemoteOperation.Hello(PROTOCOL_VERSION, options.appVersion, channel.address, transfer = true)) { reply ->
            when (reply) {
                is Reply.Success -> greeted(decodeHello(reply.data), channel.address)
                is Reply.Failure -> refused(reply.error)
                else -> Unit
            }
        }
    }

    private fun greeted(hello: Hello, address: String) {
        if (hello.protocol != PROTOCOL_VERSION.toLong()) {
            end(if (hello.protocol < PROTOCOL_VERSION) LinkStatus.UpdateComputer else LinkStatus.UpdateApp)
            return
        }
        channel?.batchLimit = hello.batchLimit
        channel?.protobufAppend = hello.protobufAppend
        channel?.zstd = hello.zstd
        stopPingDeadline()
        onlineSince = tools.uptime()
        status = LinkStatus.Online
        reason = null
        if (isKeptAlive) ping(BACKGROUND_PING_TIMEOUT) else schedulePing()
        events.online(hello, address)
    }

    private fun refused(error: RemoteError) {
        when (error.code) {
            ErrorCode.NotPaired -> end(LinkStatus.Revoked)
            ErrorCode.UnsupportedVersion ->
                end(if ((error.min ?: 0) > PROTOCOL_VERSION) LinkStatus.UpdateApp else LinkStatus.UpdateComputer)
            else -> channel?.close()
        }
    }

    private fun receive(message: ComputerMessage) {
        when (message) {
            is ComputerMessage.Response -> {
                val pending = waiting.remove(message.id) ?: return
                val onReply = pending.onReply
                if (isForeground && status == LinkStatus.Online && pingDeadline == null && pending.sentAt > pingBase) {
                    schedulePing(pending.sentAt)
                }
                when (val outcome = message.outcome) {
                    is Outcome.Success -> onReply(Reply.Success(outcome.data))
                    is Outcome.Failure -> onReply(Reply.Failure(outcome.error))
                }
            }
            is ComputerMessage.Bye -> when (message.reason) {
                ByeReason.Revoked -> end(LinkStatus.Revoked)
                ByeReason.Replaced -> end(LinkStatus.Replaced)
                // Noted first, so losing the connection does not look like a break.
                ByeReason.Quit -> leave(LinkStatus.Quit)
                ByeReason.Disabled -> leave(LinkStatus.Disabled)
                null -> channel?.close()
            }
            else -> events.received(message)
        }
    }

    private fun leave(why: LinkStatus) {
        reason = why
        channel?.close()
    }

    private fun end(final: LinkStatus) {
        val unanswered = drop()
        changeStatus(final)
        unanswered.forEach { it(Reply.Lost) }
    }

    private fun lost(channel: Channel) {
        if (this.channel !== channel) return
        val wasStable = onlineSince?.let { tools.uptime() - it >= STABLE_AFTER } == true
        val unanswered = drop()
        if (isStarted) {
            if (wasStable) failures = 0
            if (wasStable && reason == null) {
                changeStatus(if (hasNetwork) LinkStatus.Reconnecting else LinkStatus.NoNetwork)
                connect()
            } else {
                failed()
            }
        }
        unanswered.forEach { it(Reply.Lost) }
    }

    private fun failed() {
        if (!isStarted) return
        val delays = if (isKeptAlive) BACKGROUND_RETRY_DELAYS else RETRY_DELAYS
        val delay = delays[minOf(failures, delays.size - 1)]
        failures += 1
        if (failures >= FAILURES_UNTIL_UNREACHABLE && hasNetwork && reason == null) reason = LinkStatus.Unreachable
        val why = reason
        if (!hasNetwork) changeStatus(LinkStatus.NoNetwork)
        else if (why != null) changeStatus(why)
        else if (status == LinkStatus.Online) changeStatus(LinkStatus.Reconnecting)
        retryTimer?.cancel()
        isPaused = isAsleep
        if (!isPaused) retryTimer = tools.after(delay) { connect() }
    }

    private fun disconnect() {
        drop().forEach { it(Reply.Lost) }
    }

    /**
     * Ends whatever is open or being opened, without deciding what happens next. Returns those who still
     * wait for an answer, to be told once the new state is known.
     */
    private fun drop(): List<(Reply) -> Unit> {
        retryTimer?.cancel()
        pingTimer?.cancel()
        stopPingDeadline()
        val attempt = attempt
        val channel = channel
        val unanswered = waiting.values.map { it.onReply }
        this.attempt = null
        this.channel = null
        waiting = LinkedHashMap()
        onlineSince = null
        attempt?.cancel()
        channel?.close()
        return unanswered
    }

    private fun schedulePing(base: Long = tools.uptime()) {
        pingTimer?.cancel()
        if (isForeground) {
            pingBase = base
            val remaining = (PING_INTERVAL - (tools.uptime() - base)).coerceAtLeast(0L)
            pingTimer = tools.after(remaining) { ping(PING_TIMEOUT) }
        } else if (isKeptAlive) pingTimer = tools.after(BACKGROUND_PING_INTERVAL) { ping(BACKGROUND_PING_TIMEOUT) }
    }

    private fun ping(timeout: Long) {
        pingTimer?.cancel()
        startPingDeadline(timeout)
        request(RemoteOperation.Ping(background = isKeptAlive)) { reply ->
            if (reply is Reply.Lost) return@request
            stopPingDeadline()
            schedulePing()
        }
    }

    private fun startPingDeadline(timeout: Long) {
        stopPingDeadline()
        pingTimeout = timeout
        pingDeadline = tools.after(timeout) { channel?.close() }
    }

    /** Any data proves the connection alive: the answer may be queued behind a very long message. */
    private fun extendPingDeadline() {
        if (pingDeadline != null) startPingDeadline(pingTimeout)
    }

    private fun stopPingDeadline() {
        pingDeadline?.cancel()
        pingDeadline = null
    }

    private fun changeStatus(status: LinkStatus) {
        if (this.status == status) return
        this.status = status
        events.offline(status)
    }
}
