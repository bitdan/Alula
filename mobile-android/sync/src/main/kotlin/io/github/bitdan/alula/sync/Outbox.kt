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

    public data object Storage : SendFailure
    public data object TooLong : SendFailure

    /** The computer does not take one of the pictures. */
    public data object ImageRefused : SendFailure

    /** This device can no longer read one of the pictures. */
    public data object ImageLost : SendFailure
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
    val images: List<LocalImage> = emptyList(),
    /** The `epoch` of the computer that has all of [images]. It loses them when it restarts. */
    val uploadedTo: String? = null,
)

/** The computer remembers results for at least this long. */
private const val RESULT_KEPT = 24 * 60 * 60 * 1000L

/** What a new connection means for messages without an answer. */
internal fun afterReconnect(messages: List<OutgoingMessage>, epoch: String, now: Long, rejected: Set<String> = emptySet()): List<OutgoingMessage> = messages.map { message ->
    if (message.epoch != null && message.id in rejected && message.state != SendState.Delivered && message.state != SendState.Failed) {
        return@map message.copy(state = SendState.Failed, failure = SendFailure.Refused(ErrorCode.Failed))
    }
    val isUnanswered = message.state == SendState.Sent || message.state == SendState.Waiting
    if (message.epoch == null || !isUnanswered) return@map message
    // A clock rollback before creation makes the remaining deduplication window unknown.
    val canResend = message.epoch == epoch && message.createdAt in 0L..now && now - message.createdAt < RESULT_KEPT
    message.copy(state = if (canResend) SendState.Waiting else SendState.Unsure)
}

/**
 * The next message to send. Within a session the order is kept: nothing overtakes a message whose
 * pictures are on their way, or wait for those of another one. Other sessions do not wait.
 */
internal fun nextToSend(messages: List<OutgoingMessage>, uploading: String?, epoch: String): OutgoingMessage? {
    val blocked = HashSet<String>()
    return messages.find { message ->
        if (message.state != SendState.Waiting || message.sessionKey in blocked) return@find false
        val isReady = message.id != uploading && (uploading == null || !needsUpload(message, epoch))
        if (!isReady) blocked += message.sessionKey
        isReady
    }
}

/** Not when it left before: then the computer had its pictures, and may even have carried it out. */
internal fun needsUpload(message: OutgoingMessage, epoch: String): Boolean =
    message.images.isNotEmpty() && message.uploadedTo != epoch && message.epoch == null
