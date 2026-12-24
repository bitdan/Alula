package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.Delivery
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.Wire

public enum class SendState(override val wire: String) : Wire {
    /** May be sent at any time: it never left this device, or the computer remembers whether it carried it out. */
    Waiting("waiting"),

    /** Left this device, no answer yet. */
    Sent("sent"),

    /** The computer has it. Shown until the same message appears in the conversation or the queue. */
    Delivered("delivered"),
    Failed("failed"),

    /** Left this device, and nobody knows any more whether it was carried out. */
    Unsure("unsure"),
}

public sealed interface SendFailure {
    public data class Refused(val code: ErrorCode) : SendFailure

    public data object SessionGone : SendFailure

    public data object TooLong : SendFailure
}

public data class OutgoingMessage(
    /** Also the request's id: the same on every resend, so the computer carries it out once. */
    val id: String,
    val sessionKey: String,
    val text: String,
    val delivery: Delivery,
    /** Unix milliseconds. */
    val createdAt: Long,
    val state: SendState = SendState.Waiting,
    /** The computer's `epoch` when the message left this device. Null when it never did. */
    val epoch: String? = null,
    val failure: SendFailure? = null,
)

/** The computer remembers results for at least this long. */
private const val RESULT_KEPT = 24 * 60 * 60 * 1000L

/** What a new connection means for messages without an answer. */
internal fun afterReconnect(messages: List<OutgoingMessage>, epoch: String, now: Long): List<OutgoingMessage> = messages.map { message ->
    val isUnanswered = message.state == SendState.Sent || message.state == SendState.Waiting
    if (message.epoch == null || !isUnanswered) return@map message
    val canResend = message.epoch == epoch && now - message.createdAt < RESULT_KEPT
    message.copy(state = if (canResend) SendState.Waiting else SendState.Unsure)
}
