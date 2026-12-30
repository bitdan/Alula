package io.github.bitdan.alula.platform

import android.content.ActivityNotFoundException
import android.content.ClipData
import android.content.ComponentName
import android.content.ContentValues
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.graphics.Bitmap
import android.graphics.ImageDecoder
import android.net.Uri
import android.os.Environment
import android.util.LruCache
import android.provider.MediaStore.Images
import android.provider.MediaStore.MediaColumns
import androidx.core.content.FileProvider
import io.github.bitdan.alula.MainActivity
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import java.nio.ByteBuffer
import kotlin.math.roundToInt
import kotlin.math.sqrt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

// Pictures of conversations on their way to the screen, the album and other apps.

/** What claims to have more is not even begun. */
private const val MAX_PIXELS = 64_000_000L

/** In memory. More than any screen shows, and within what every device can draw. */
private const val SHOWN_PIXELS = 16_000_000f
private const val SHOWN_EDGE = 8192f

/** Two at a time: a photo takes a lot of memory while it is decoded. */
internal val decoding = Dispatchers.Default.limitedParallelism(2)

/** With the longer side up to [edge], or as large as can be shown. Null for what is no picture or too large. */
suspend fun decodePicture(data: ByteArray, edge: Int? = null): Bitmap? = withContext(decoding) {
    decode(edge) { ImageDecoder.createSource(ByteBuffer.wrap(data)) }
}

private val thumbnails = object : LruCache<String, Bitmap>(12 * 1024 * 1024) {
    override fun sizeOf(key: String, value: Bitmap) = value.allocationByteCount
}

private var thumbnailGeneration = 0L

internal fun clearTransferThumbnails() {
    synchronized(thumbnails) {
        thumbnailGeneration++
        thumbnails.evictAll()
    }
}

private inline fun cachedThumbnail(key: String, load: () -> Bitmap?): Bitmap? {
    val generation = synchronized(thumbnails) {
        thumbnails.get(key)?.let { return it }
        thumbnailGeneration
    }
    val bitmap = load() ?: return null
    synchronized(thumbnails) {
        if (generation == thumbnailGeneration) thumbnails.put(key, bitmap)
    }
    return bitmap
}

/** A clipboard preview belongs only to the confirmation dialog. */
internal suspend fun pastePreview(resolver: ContentResolver, uri: Uri): Bitmap? = withContext(decoding) {
    decode(480) { ImageDecoder.createSource(resolver, uri) }
}

internal suspend fun receivedThumbnail(resolver: ContentResolver, uri: Uri, id: String): Bitmap? = withContext(decoding) {
    val key = "$id/$uri"
    cachedThumbnail(key) { decode(480) { ImageDecoder.createSource(resolver, uri) } }
}

internal suspend fun receivedVideoThumbnail(resolver: ContentResolver, uri: Uri, id: String): Bitmap? = withContext(decoding) {
    val key = "video/$id/$uri"
    try {
        cachedThumbnail(key) { resolver.loadThumbnail(uri, android.util.Size(480, 480), null) }
    } catch (_: IOException) {
        null
    } catch (_: RuntimeException) {
        null
    }
}

/** Called on the transfer worker, while the private copy still exists. */
@Synchronized
internal fun saveSentPreview(copy: File, preview: File, video: Boolean) {
    try {
        val bitmap = if (video) {
            android.media.ThumbnailUtils.createVideoThumbnail(copy, android.util.Size(384, 384), null)
        } else decode(384, software = true) { ImageDecoder.createSource(copy) } ?: return
        val data = ByteArrayOutputStream()
        try {
            if (!bitmap.compress(Bitmap.CompressFormat.JPEG, 70, data) || data.size() > 64 * 1024) return
        } finally {
            bitmap.recycle()
        }
        preview.outputStream().use { data.writeTo(it) }
    } catch (_: IOException) {
        preview.delete()
    } catch (_: RuntimeException) {
        preview.delete()
    } catch (_: OutOfMemoryError) {
        preview.delete()
    }
}

internal fun decode(edge: Int?, software: Boolean = false, partial: Boolean = false, source: () -> ImageDecoder.Source): Bitmap? {
    return try {
        ImageDecoder.decodeBitmap(source()) { decoder, info, _ ->
            if (partial) decoder.setOnPartialImageListener { it.error == ImageDecoder.DecodeException.SOURCE_INCOMPLETE }
            if (software) decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
            val width = info.size.width
            val height = info.size.height
            if (width.toLong() * height > MAX_PIXELS) throw IOException("Too large")
            val most = edge?.toFloat() ?: SHOWN_EDGE
            val scale = minOf(1f, most / maxOf(width, height), sqrt(SHOWN_PIXELS / width / height))
            decoder.setTargetSize((width * scale).roundToInt().coerceAtLeast(1), (height * scale).roundToInt().coerceAtLeast(1))
        }
    } catch (_: IOException) {
        null
    } catch (_: RuntimeException) {
        null
    } catch (_: OutOfMemoryError) {
        null
    }
}

private class Format(val type: String, val ending: String)

/** By its first bytes. The computer sends nothing else. */
private fun formatOf(data: ByteArray): Format {
    fun has(at: Int, text: String) = data.size >= at + text.length && text.indices.all { data[at + it] == text[it].code.toByte() }
    return when {
        has(1, "PNG") -> Format("image/png", "png")
        has(0, "GIF8") -> Format("image/gif", "gif")
        has(0, "RIFF") && has(8, "WEBP") -> Format("image/webp", "webp")
        has(0, "BM") -> Format("image/bmp", "bmp")
        else -> Format("image/jpeg", "jpg")
    }
}

private fun nameOf(id: String, format: Format) = "Alula-${id.take(12)}.${format.ending}"

/** Into the album. Adding a picture needs no permission. */
suspend fun savePicture(context: Context, id: String, data: ByteArray): Boolean {
    val format = formatOf(data)
    return saveToAlbum(context, nameOf(id, format), format.type) { it.write(data) }
}

internal suspend fun saveReceivedPicture(context: Context, name: String, source: Uri): Boolean =
    saveToAlbum(context, name, typeOf(name)) { output ->
        checkNotNull(context.contentResolver.openInputStream(source)).use { it.copyTo(output) }
    }

private suspend fun saveToAlbum(context: Context, name: String, mime: String, write: (java.io.OutputStream) -> Unit): Boolean = withContext(Dispatchers.IO) {
    val resolver = context.contentResolver
    val values = ContentValues().apply {
        put(MediaColumns.DISPLAY_NAME, name)
        put(MediaColumns.MIME_TYPE, mime)
        put(MediaColumns.RELATIVE_PATH, "${Environment.DIRECTORY_PICTURES}/Alula")
        // Nobody else sees it before it is complete.
        put(MediaColumns.IS_PENDING, 1)
    }
    val uri = runCatching { resolver.insert(Images.Media.EXTERNAL_CONTENT_URI, values) }.getOrNull() ?: return@withContext false
    val isSaved = runCatching {
        checkNotNull(resolver.openOutputStream(uri)).use(write)
        resolver.update(uri, ContentValues().apply { put(MediaColumns.IS_PENDING, 0) }, null, null) > 0
    }.getOrDefault(false)
    if (!isSaved) runCatching { resolver.delete(uri, null, null) }
    isSaved
}

private fun sharedFolder(context: Context) = File(context.cacheDir, "shared")

/** False when it could not be written, or no app takes it. */
suspend fun sharePicture(context: Context, id: String, data: ByteArray): Boolean {
    val format = formatOf(data)
    val uri = sharedPictureUri(context, id, data) ?: return false
    val send = Intent(Intent.ACTION_SEND).setType(format.type).putExtra(Intent.EXTRA_STREAM, uri)
    send.clipData = ClipData.newRawUri(null, uri)
    val chooser = Intent.createChooser(send.addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION), null)
    // This app takes pictures too, but not from itself.
    chooser.putExtra(Intent.EXTRA_EXCLUDE_COMPONENTS, arrayOf(ComponentName(context, MainActivity::class.java)))
    return try {
        context.startActivity(chooser)
        true
    } catch (_: ActivityNotFoundException) {
        false
    }
}

/** Keep separate files until restart so a second share cannot invalidate the first one. */
suspend fun sharedPictureUri(context: Context, id: String, data: ByteArray): Uri? = withContext(Dispatchers.IO) {
    runCatching {
        val folder = File(sharedFolder(context), java.util.UUID.randomUUID().toString()).apply { mkdirs() }
        val file = File(folder, nameOf(id.filter { it.isLetterOrDigit() }, formatOf(data))).apply { writeBytes(data) }
        FileProvider.getUriForFile(context, "${context.packageName}.photos", file)
    }.getOrNull()
}


fun deleteShared(context: Context) {
    sharedFolder(context).deleteRecursively()
}
