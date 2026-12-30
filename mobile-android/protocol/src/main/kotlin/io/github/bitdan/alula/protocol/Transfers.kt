package io.github.bitdan.alula.protocol

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.doubleOrNull

// Text and files between this device and the computer, section 12 of the protocol. Apart from the
// conversations: nothing in here reaches an agent.

public enum class TransferState(override val wire: String) : Wire {
    /** Waits for its turn, or was interrupted. */
    Waiting("waiting"),
    Moving("moving"),

    /** Arrived, and checked. */
    Done("done"),
    Cancelled("cancelled"),
    Expired("expired"),
    Failed("failed"),

    /** For what this version does not know. It is shown, and left alone. */
    Unknown(""),
    ;

    /** Never changes again. */
    public val isOver: Boolean get() = this == Done || this == Cancelled || this == Expired || this == Failed
}

/** Why something did not arrive. */
public enum class TransferLoss(override val wire: String) : Wire {
    NoSpace("no_space"),
    NoFolder("no_folder"),
    Unwritable("unwritable"),
    TooLarge("too_large"),

    /** The original is gone, or not what it was. */
    Changed("changed"),

    /** What arrived is not what was sent. */
    Mismatch("mismatch"),
    Other("other"),
}

public sealed interface TransferPlace {
    /** This device. */
    public data object Me : TransferPlace

    public data object Computer : TransferPlace

    /** Also for places this version does not know. */
    public data class Device(val id: String, val name: String) : TransferPlace
}

public sealed interface TransferContent {
    public data class Text(val text: String) : TransferContent

    /** [name] comes from elsewhere, and is not safe as the name of a file. */
    public data class File(val name: String, val size: Long, val sha256: String) : TransferContent

    /** For what this version does not know. */
    public data object Unknown : TransferContent
}

/** One thing that was sent. [id] is given by whoever sends it. */
public data class TransferItem(
    val id: String,
    val from: TransferPlace,
    val to: TransferPlace,
    /** Unix milliseconds. */
    val at: Long,
    val content: TransferContent,
    val state: TransferState,
    /** Only when it [failed][TransferState.Failed]. */
    val loss: TransferLoss? = null,
    /** How many bytes the receiver has. */
    val have: Long = 0,
    /** When it is given up, unless something happens before. */
    val until: Long? = null,
    /** Required on received records. Local sends have no sequence until acknowledged. */
    val seq: Long? = null,
    val replyTo: String? = null,
    val asFile: Boolean = false,
) {
    public val isIncoming: Boolean get() = from != TransferPlace.Me
}

/** In bytes. [window] is how much of a file may be on its way without an answer. */
public data class TransferLimits(val bytes: Long, val text: Long, val window: Long)

/** The newest first. */
public data class TransferPage(val items: List<TransferItem>, val more: Boolean)

internal fun decodeTransferLimits(value: JsonElement?): TransferLimits? {
    val limits = value.fieldsOrNull() ?: return null
    return TransferLimits(limits["bytes"].count(), limits["text"].count(), limits["window"].count())
}

/** The answer to `transfer.list`. */
public fun decodeTransferPage(data: JsonElement?): TransferPage =
    TransferPage(data.fields()["items"].list().map(::decodeTransferItem), data.fields()["more"].flag())

/** The answer to `transfer.text`, `transfer.offer`, `transfer.cancel` and `transfer.finish`. */
public fun decodeTransferred(data: JsonElement?): TransferItem = decodeTransferItem(data.fields()["item"])

public fun decodeTransferItem(value: JsonElement?): TransferItem {
    val item = value.fields()
    val state = TransferState.entries.find { it.wire == item["state"].text() } ?: TransferState.Unknown
    val text = item["text"].textOrNull()
    val name = item["name"].textOrNull()
    return TransferItem(
        id = item["item"].text(),
        replyTo = item["replyTo"].textOrNull(),
        asFile = item["asFile"].flag(),
        from = decodePlace(item["from"]),
        to = decodePlace(item["to"]),
        at = item["at"].count(),
        content = when {
            text != null -> TransferContent.Text(text)
            name != null -> TransferContent.File(name, maxOf(item["size"].count(), 0), item["sha256"].text())
            else -> TransferContent.Unknown
        },
        state = state,
        loss = if (state == TransferState.Failed) TransferLoss.entries.find { it.wire == item["why"].text() } ?: TransferLoss.Other else null,
        have = maxOf(item["have"].count(), 0),
        until = item["until"].numberOrNull(),
        seq = (item["seq"] as? JsonPrimitive)?.takeUnless { it.isString }?.doubleOrNull
            ?.takeIf { it in 1.0..9_007_199_254_740_991.0 && it % 1.0 == 0.0 }?.toLong(),
    )
}

private fun decodePlace(value: JsonElement?): TransferPlace {
    val place = value.fields()
    return when (place["kind"].text()) {
        "me" -> TransferPlace.Me
        "computer" -> TransferPlace.Computer
        else -> TransferPlace.Device(place["device"].text(), place["name"].text())
    }
}
