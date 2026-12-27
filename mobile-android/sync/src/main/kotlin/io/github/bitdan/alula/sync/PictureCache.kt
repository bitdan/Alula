package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.PictureLoss
import io.github.bitdan.alula.protocol.PictureSize
import io.github.bitdan.alula.protocol.count
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.list
import io.github.bitdan.alula.protocol.text
import java.security.MessageDigest
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonPrimitive

/** What came of asking for a picture. */
public sealed interface PictureResult {
    /** A picture as it was written, never larger than [io.github.bitdan.alula.protocol.MAX_PICTURE_BYTES]. Not to be trusted. */
    public class Got(public val data: ByteArray) : PictureResult

    public data class Missing(val why: PictureLoss) : PictureResult

    /** It is not on this device, and there is no connection to the computer. */
    public data object Offline : PictureResult

    /** Worth another try. */
    public data object Failed : PictureResult
}

private const val INDEX = "pictures"
private const val PICTURE = "picture/"

/** All pictures of one computer together. */
internal const val PICTURE_SPACE = 200L * 1024 * 1024

/** A larger one is not kept, or it would push out too many others. */
internal const val LARGEST_KEPT = 16 * 1024 * 1024

/** Pictures of conversations, encrypted like all the rest. The least recently used go first. */
internal class PictureCache(private val store: Store, private val space: Long = PICTURE_SPACE) {
    /** By the name of the picture: how many bytes it has. The last was used last. */
    private val kept = LinkedHashMap<String, Long>(16, 0.75f, true)

    val used: Long get() = kept.values.sum()

    fun clear() {
        kept.keys.forEach { store.remove(PICTURE + it) }
        kept.clear()
        save()
    }

    fun restore() {
        for (one in store.readJson(INDEX).list()) kept[one.fields()["name"].text()] = one.fields()["size"].count()
    }

    /** Null when it is not here. */
    fun read(id: String, size: PictureSize): ByteArray? {
        val name = nameOf(id, size)
        if (kept[name] == null) return null
        return store.read(PICTURE + name) ?: null.also { remove(name) }
    }

    fun add(id: String, size: PictureSize, data: ByteArray) {
        if (data.size > minOf(space, LARGEST_KEPT.toLong())) return
        kept[nameOf(id, size)] = data.size.toLong()
        var used = kept.values.sum()
        val oldest = kept.entries.toList()
        for ((name, bytes) in oldest) {
            if (used <= space) break
            store.remove(PICTURE + name)
            kept.remove(name)
            used -= bytes
        }
        // Listed first: if the app dies in between, the file can still be found and deleted.
        save()
        store.write(PICTURE + nameOf(id, size), data)
    }

    private fun remove(name: String) {
        kept.remove(name)
        store.remove(PICTURE + name)
        save()
    }

    private fun save() =
        store.writeJson(INDEX, JsonArray(kept.map { (name, size) -> record("name" to text(name), "size" to JsonPrimitive(size)) }))

    private fun nameOf(id: String, size: PictureSize) = "$id/${size.wire}"
}

/** The name of a picture, the same on the computer. */
internal fun pictureId(data: ByteArray): String =
    MessageDigest.getInstance("SHA-256").digest(data).joinToString("") { "%02x".format(it) }
