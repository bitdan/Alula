package io.github.bitdan.alula.connection

import io.github.bitdan.alula.protocol.KeyPair

/** What came of trying one address. */
public enum class ProbeOutcome {
    /** The computer is there: it has proved that it holds the key. */
    Works,

    /** Nothing came back. */
    Silent,

    /** The device at this address said that nothing listens on this port. */
    Refused,

    /** Something took the connection and ended it at once, without any answer. */
    Dropped,

    /** Something answers there, but it is not this computer. */
    Stranger,

    /** This device has no network, so nothing is known about the address. */
    NoNetwork,
}

/** [took]: milliseconds. */
public data class ProbeResult(val outcome: ProbeOutcome, val took: Long)

/**
 * Up to here the end of a connection counts as "at once". A proxy app that found no way to the computer gives
 * up on its own after some seconds, commonly five. A relayed way there and back was seen to take 1.5 s.
 */
private const val AT_ONCE = 3000L

/**
 * What a socket that ended before the computer proved itself says about the address.
 *
 * That there was a connection is no proof that the computer was reached. A proxy app with a virtual network
 * interface takes every connection on the phone itself, and only then looks for a way to the computer. When
 * that fails, all the phone sees is a connection that ends without an HTTP answer. How long that took is the
 * only hint to why: at once when somebody turned it down on the way or at the computer, and after some
 * seconds when nobody answered the proxy app either. It stays a hint, so the texts for it say "may".
 *
 * An Alula with another key does open the WebSocket. It cannot read the first message, and hangs up.
 */
internal fun judge(reason: CloseReason, hasOpened: Boolean, took: Long): ProbeOutcome = when {
    hasOpened || reason == CloseReason.NoWebSocket -> ProbeOutcome.Stranger
    reason == CloseReason.Refused -> ProbeOutcome.Refused
    reason == CloseReason.Ended && took <= AT_ONCE -> ProbeOutcome.Dropped
    else -> ProbeOutcome.Silent
}

/**
 * Finds out whether the computer answers at [address], and hangs up as soon as it proved itself. Nothing is
 * sent after the handshake. Until then the computer does nothing: this device does not count as connected,
 * and a connection that it already has stays. [onResult] is called once, and not at all after cancelling.
 */
public fun probe(
    address: String,
    computerKey: ByteArray,
    device: KeyPair,
    tools: ConnectionTools,
    onResult: (ProbeResult) -> Unit,
): Cancellable {
    val attempt = Attempt(address, computerKey, device, tools) { attempt, channel ->
        val result = ProbeResult(if (channel == null) attempt.failure else ProbeOutcome.Works, attempt.took)
        channel?.close()
        onResult(result)
    }
    return Cancellable(attempt::cancel)
}
