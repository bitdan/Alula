package io.github.bitdan.alula.protocol

import kotlinx.serialization.json.JsonElement

// The pictures of a question. Their content comes on a connection of its own.

/** Nobody sends a larger one. */
public const val MAX_PICTURE_BYTES: Long = 32L * 1024 * 1024

public sealed interface EntryImage {
    /** [id] is the SHA-256 of the picture, so the same picture has the same one everywhere. [width] and [height] are as it is seen. */
    public data class Here(val id: String, val width: Int, val height: Int, val bytes: Long) : EntryImage

    /** The computer is still preparing it, and sends the entry again after that. The size is null when not known yet. */
    public data class Coming(val width: Int?, val height: Int?) : EntryImage

    public data class Missing(val why: PictureLoss) : EntryImage
}

/** Why a picture cannot be shown. */
public enum class PictureLoss(override val wire: String) : Wire {
    /** Deleted from the computer after some time. */
    Gone("gone"),

    /** Too large or damaged. Also stands for every reason this version does not know. */
    Broken("broken"),
}

public enum class PictureSize(override val wire: String) : Wire { Thumb("thumb"), Full("full") }

/** The answer to `media.get`. After [Follows] that many bytes come. */
public sealed interface PictureAnswer {
    public data class Follows(val bytes: Long) : PictureAnswer

    public data class Missing(val why: PictureLoss) : PictureAnswer
}

internal fun decodeImages(value: JsonElement?): List<EntryImage> = value.list().map(::decodeEntryImage)

public fun decodeEntryImage(value: JsonElement?): EntryImage {
    val image = value.fields()
    val id = image["image"].textOrNull()
    val why = image["why"].textOrNull()
    val width = image["width"].numberOrNull()?.toInt()
    val height = image["height"].numberOrNull()?.toInt()
    return when {
        id != null -> EntryImage.Here(id, width ?: 0, height ?: 0, image["bytes"].count())
        why != null -> EntryImage.Missing(lossNamed(why))
        else -> EntryImage.Coming(width, height)
    }
}

public fun decodePictureAnswer(data: JsonElement?): PictureAnswer {
    val answer = data.fields()
    val why = answer["why"].textOrNull()
    return if (why != null) PictureAnswer.Missing(lossNamed(why)) else PictureAnswer.Follows(answer["bytes"].count())
}

private fun lossNamed(name: String) = PictureLoss.entries.find { it.wire == name } ?: PictureLoss.Broken
