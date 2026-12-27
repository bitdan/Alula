package io.github.bitdan.alula.platform

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.ColorSpace
import android.graphics.ImageDecoder
import android.graphics.Paint
import android.graphics.Rect
import android.net.Uri
import androidx.core.content.FileProvider
import androidx.core.graphics.createBitmap
import io.github.bitdan.alula.sync.PreparedImage
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException
import kotlin.math.roundToInt
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private class Quality(val edge: Int, val compression: Int)

/** Tried one after another until the picture is small enough. The first is sharp enough to read a screenshot. */
private val Qualities = listOf(Quality(2048, 80), Quality(2048, 60), Quality(1536, 60), Quality(1024, 50))
private val Thumbnail = Quality(192, 60)

/** Up to [maxBytes] as a JPEG. Null when it cannot be read or does not get small enough. */
suspend fun preparePicture(context: Context, uri: Uri, maxBytes: Long): PreparedImage? = withContext(Dispatchers.IO) {
    try {
        val picture = decode(context, uri)
        try {
            Qualities.asSequence().map { encode(picture, it) }.find { it.size <= maxBytes }?.let { sent(it, encode(picture, Thumbnail)) }
        } finally {
            picture.recycle()
        }
    } catch (_: IOException) {
        null
    } catch (_: SecurityException) {
        null
    } catch (_: IllegalArgumentException) {
        null
    }
}

/** With the size it was made in, which the computer will find in it too. */
private fun sent(data: ByteArray, thumbnail: ByteArray): PreparedImage {
    val size = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(data, 0, data.size, size)
    return PreparedImage(data, thumbnail, size.outWidth, size.outHeight)
}

/** Already turned the way the camera was held, and never larger in memory than what is sent. */
private fun decode(context: Context, uri: Uri): Bitmap =
    ImageDecoder.decodeBitmap(ImageDecoder.createSource(context.contentResolver, uri)) { decoder, info, _ ->
        val scale = scaleTo(Qualities.first().edge, info.size.width, info.size.height)
        decoder.setTargetSize(scaled(info.size.width, scale), scaled(info.size.height, scale))
        decoder.setTargetColorSpace(ColorSpace.get(ColorSpace.Named.SRGB))
        decoder.allocator = ImageDecoder.ALLOCATOR_SOFTWARE
        // A file with a damaged end still shows in the album, so it is taken as far as it can be read.
        decoder.setOnPartialImageListener { true }
    }

/** Draws the pixels anew, so nothing else of the file is left: no place, time or camera. */
private fun encode(picture: Bitmap, quality: Quality): ByteArray {
    val scale = scaleTo(quality.edge, picture.width, picture.height)
    val copy = createBitmap(scaled(picture.width, scale), scaled(picture.height, scale))
    try {
        Canvas(copy).apply {
            // A JPEG has no transparency.
            drawColor(Color.WHITE)
            drawBitmap(picture, null, Rect(0, 0, copy.width, copy.height), Paint(Paint.FILTER_BITMAP_FLAG))
        }
        return ByteArrayOutputStream().also { copy.compress(Bitmap.CompressFormat.JPEG, quality.compression, it) }.toByteArray()
    } finally {
        copy.recycle()
    }
}

private fun scaleTo(edge: Int, width: Int, height: Int): Float = minOf(1f, edge.toFloat() / maxOf(width, height))

private fun scaled(length: Int, scale: Float): Int = (length * scale).roundToInt().coerceAtLeast(1)

private fun photoFolder(context: Context) = File(context.cacheDir, "photos")

/** Where the camera app writes the next photo. */
fun newPhoto(context: Context): Uri {
    // Left behind when the app was ended while the camera was open.
    deletePhotos(context)
    val folder = photoFolder(context).apply { mkdirs() }
    return FileProvider.getUriForFile(context, "${context.packageName}.photos", File(folder, "${System.currentTimeMillis()}.jpg"))
}

/** The camera's file has the place and time in it. */
fun deletePhotos(context: Context) {
    photoFolder(context).deleteRecursively()
}
