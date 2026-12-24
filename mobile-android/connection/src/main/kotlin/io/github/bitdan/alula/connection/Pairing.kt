package io.github.bitdan.alula.connection

import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.ComputerMessage
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.KeyPair
import io.github.bitdan.alula.protocol.Outcome
import io.github.bitdan.alula.protocol.PairingLink
import io.github.bitdan.alula.protocol.Platform
import io.github.bitdan.alula.protocol.RemoteOperation
import io.github.bitdan.alula.protocol.decodePaired

private const val ANSWER_TIMEOUT = 10000L

/** An answer that got lost may be asked for again: the computer then answers without the secret. */
private const val ATTEMPTS = 2

public sealed interface PairResult {
    /** [channel] stays open and is ready for a [Link] to take over. */
    public class Paired(public val access: Access, public val channel: Channel) : PairResult

    public data class Refused(val code: ErrorCode) : PairResult

    public data object Unreachable : PairResult
}

/** Connects to the addresses of a pairing link the user has confirmed. [onResult] is called once, unless cancelled. */
public fun pairWith(
    link: PairingLink,
    device: KeyPair,
    name: String,
    platform: Platform,
    tools: ConnectionTools,
    onResult: (PairResult) -> Unit,
): Cancellable = Pairing(link, device, RemoteOperation.Pair(link.secret, name, platform), tools, onResult).also { it.connect() }

private class Pairing(
    private val link: PairingLink,
    private val device: KeyPair,
    private val request: RemoteOperation.Pair,
    private val tools: ConnectionTools,
    private val onResult: (PairResult) -> Unit,
) : Cancellable {
    private val id = tools.createId()
    private var attemptsLeft = ATTEMPTS
    private var channel: Channel? = null

    /** What to stop when the user has enough of waiting. */
    private var current: Cancellable? = null
    private var isOver = false

    fun connect() {
        attemptsLeft -= 1
        current = raceChannels(link.addresses, link.publicKey, device, tools) { channel ->
            if (channel == null) finish(PairResult.Unreachable) else ask(channel)
        }
    }

    override fun cancel() {
        isOver = true
        current?.cancel()
        channel?.close()
    }

    private fun ask(channel: Channel) {
        this.channel = channel
        current = tools.after(ANSWER_TIMEOUT) { channel.close() }
        channel.listen(object : ChannelEvents {
            override fun active() = Unit

            override fun received(message: ComputerMessage) {
                if (message !is ComputerMessage.Response || message.id != id || isOver) return
                current?.cancel()
                when (val outcome = message.outcome) {
                    is Outcome.Success -> finish(PairResult.Paired(decodePaired(outcome.data), channel))
                    is Outcome.Failure -> {
                        finish(PairResult.Refused(outcome.error.code))
                        channel.close()
                    }
                }
            }

            override fun closed() {
                current?.cancel()
                if (isOver) return
                if (attemptsLeft > 0) connect() else finish(PairResult.Unreachable)
            }
        })
        channel.send(id, request)
    }

    private fun finish(result: PairResult) {
        isOver = true
        onResult(result)
    }
}
