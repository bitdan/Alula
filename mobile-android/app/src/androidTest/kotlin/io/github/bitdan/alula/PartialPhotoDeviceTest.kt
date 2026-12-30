package io.github.bitdan.alula

import android.graphics.Bitmap
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.bitdan.alula.platform.partialThumbnail
import java.io.File
import kotlin.random.Random
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class PartialPhotoDeviceTest {
    @Test
    fun decodesOnlyTheAvailableJpegPrefix() = runBlocking {
        val directory = InstrumentationRegistry.getInstrumentation().targetContext.cacheDir
        val part = File.createTempFile("preview", ".in", directory)
        try {
            val random = Random(42)
            val pixels = IntArray(768 * 512) { random.nextInt() or 0xff000000.toInt() }
            val photo = Bitmap.createBitmap(pixels, 768, 512, Bitmap.Config.ARGB_8888)
            part.outputStream().use { assertTrue(photo.compress(Bitmap.CompressFormat.JPEG, 90, it)) }
            photo.recycle()
            val length = 131_072
            assertTrue(part.length() > length)
            part.writeBytes(part.readBytes().copyOf(length))
            val thumbnail = checkNotNull(partialThumbnail(part.path, length))
            assertEquals(384, thumbnail.width)
            assertEquals(256, thumbnail.height)
            assertNull(partialThumbnail(part.path, length * 2))
            part.writeBytes(ByteArray(length))
            assertNull(partialThumbnail(part.path, length))
        } finally {
            part.delete()
        }
    }
}
