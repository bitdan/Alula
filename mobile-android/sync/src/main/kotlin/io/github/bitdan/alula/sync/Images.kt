package io.github.bitdan.alula.sync

import io.github.bitdan.alula.connection.Reply
import io.github.bitdan.alula.protocol.EntryImage
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.RemoteOperation
import io.github.bitdan.alula.protocol.decodeHave
import io.github.bitdan.alula.protocol.list
import io.github.bitdan.alula.protocol.text
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive

/** A picture ready to be sent. The picture itself is kept apart until the message has arrived. */
public data class LocalImage(
    /** Also names it to the computer. */
    val id: String,
    /** Bytes of the JPEG. */
    val size: Int,
    /** A small copy as a JPEG in base64, to show without reading the picture back. */
    val thumbnail: String,
    /** The way the computer will list it once the message has arrived. */
    val picture: EntryImage.Here,
)

/** A picture made small enough and without anything the camera wrote into it, both as a JPEG. */
public class PreparedImage(public val data: ByteArray, public val thumbnail: ByteArray, public val width: Int, public val height: Int)

private const val INDEX = "images"
private const val IMAGE = "image/"

/** The pictures of drafts and of messages still to be sent. */
internal class ImageStore(private val store: Store) {
    private val kept = LinkedHashSet<String>()

    fun restore() {
        store.readJson(INDEX).list().mapTo(kept) { it.text() }
    }

    /** False when it could not be written. */
    fun add(id: String, data: ByteArray): Boolean {
        kept += id
        // Listed first: if the app dies in between, the file can still be found and deleted.
        saveIndex()
        store.write(IMAGE + id, data)
        return read(id)?.size == data.size
    }

    /** Null when it is gone or cannot be read. */
    fun read(id: String): ByteArray? = store.read(IMAGE + id)

    /** Deletes all but these. */
    fun keepOnly(used: Set<String>) {
        val unused = kept - used
        if (unused.isEmpty()) return
        unused.forEach { store.remove(IMAGE + it) }
        kept -= unused
        saveIndex()
    }

    private fun saveIndex() = if (kept.isEmpty()) store.remove(INDEX) else store.writeJson(INDEX, JsonArray(kept.map(::JsonPrimitive)))
}

/** Small enough for one encrypted segment. */
private const val CHUNK = 30 * 1024

/** Chunks on their way at once. More would be faster over a slow relay, but a "stop" has to wait behind them. */
private const val IN_FLIGHT = 4

/** How often the computer may ask to go back before something must be wrong. */
private const val MAX_REWINDS = 5

internal sealed interface UploadEnd {
    data object Done : UploadEnd

    data object Cancelled : UploadEnd

    /** The connection broke. The next upload goes on where this one stopped. */
    data object Interrupted : UploadEnd

    data class Refused(val code: ErrorCode) : UploadEnd
}

/** Sends a picture in chunks and goes on from what the computer already has. */
internal class ImageUpload(
    private val id: String,
    private val data: ByteArray,
    private val request: (RemoteOperation, (Reply) -> Unit) -> Unit,
    private val isCancelled: () -> Boolean,
    private val onProgress: (sent: Int) -> Unit,
    private val onEnd: (UploadEnd) -> Unit,
) {
    private class Chunk(val end: Int, var reply: Reply? = null)

    private val chunks = ArrayDeque<Chunk>()
    private var next = 0
    private var isFirst = true
    private var isOver = false
    private var rewinds = 0

    /** Where to go on once everything on its way was answered: the computer ignores that. */
    private var rewindTo: Int? = null

    /** The first chunk alone: its answer tells where to go on. */
    fun start() = send()

    private fun send() {
        val at = next
        val chunk = Chunk(minOf(at + CHUNK, data.size))
        next = chunk.end
        chunks += chunk
        request(RemoteOperation.ImagePut(id, data.size, at, data.copyOfRange(at, chunk.end))) { reply ->
            chunk.reply = reply
            work()
        }
    }

    private fun fill() {
        while (!isOver && chunks.size < IN_FLIGHT && next < data.size) send()
    }

    private fun work() {
        while (!isOver) {
            val chunk = chunks.firstOrNull() ?: return
            val reply = chunk.reply ?: return
            chunks.removeFirst()
            when {
                isCancelled() -> end(UploadEnd.Cancelled)
                reply is Reply.Lost -> end(UploadEnd.Interrupted)
                rewindTo != null -> if (chunks.isEmpty()) goOnFrom(checkNotNull(rewindTo))
                reply is Reply.Success -> took(chunk, decodeHave(reply.data))
                reply is Reply.Failure -> end(UploadEnd.Refused(reply.error.code))
                else -> end(UploadEnd.Refused(ErrorCode.BadRequest))
            }
        }
    }

    private fun took(chunk: Chunk, have: Long) {
        if (have !in 0..data.size) return end(UploadEnd.Refused(ErrorCode.Failed))
        onProgress(have.toInt())
        if (have == data.size.toLong()) return end(UploadEnd.Done)
        if (!isFirst && have >= chunk.end) return fill()
        if (!isFirst) rewinds += 1
        if (rewinds > MAX_REWINDS) return end(UploadEnd.Refused(ErrorCode.Failed))
        isFirst = false
        if (chunks.isEmpty()) goOnFrom(have.toInt()) else rewindTo = have.toInt()
    }

    private fun goOnFrom(at: Int) {
        rewindTo = null
        next = at
        fill()
    }

    private fun end(end: UploadEnd) {
        isOver = true
        onEnd(end)
    }
}
