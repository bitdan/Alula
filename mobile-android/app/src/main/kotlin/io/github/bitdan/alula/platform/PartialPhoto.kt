package io.github.bitdan.alula.platform

import android.graphics.Bitmap
import android.graphics.ImageDecoder
import io.github.bitdan.alula.sync.PartialPhoto
import java.io.DataInputStream
import java.io.FileInputStream
import java.io.IOException
import java.nio.ByteBuffer
import kotlinx.coroutines.withContext

/** Never put bytes from an unfinished transfer in the thumbnail cache. */
internal suspend fun PartialPhoto.thumbnail(): Bitmap? = partialThumbnail(path, count)

internal suspend fun partialThumbnail(path: String, count: Int): Bitmap? = withContext(decoding) {
    if (count !in 3..2_097_152) return@withContext null
    val prefix = ByteArray(count)
    try {
        DataInputStream(FileInputStream(path)).use { it.readFully(prefix) }
    } catch (_: IOException) {
        return@withContext null
    }
    if (prefix[0] != 0xff.toByte() || prefix[1] != 0xd8.toByte() || prefix[2] != 0xff.toByte()) return@withContext null
    decode(384, partial = true) { ImageDecoder.createSource(ByteBuffer.wrap(prefix)) }
}
