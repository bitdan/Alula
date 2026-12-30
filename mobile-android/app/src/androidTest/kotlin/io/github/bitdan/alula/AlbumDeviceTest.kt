package io.github.bitdan.alula

import android.content.ContentUris
import android.graphics.Bitmap
import android.provider.MediaStore.Images.Media
import android.provider.MediaStore.MediaColumns
import androidx.test.ext.junit.runners.AndroidJUnit4
import androidx.test.platform.app.InstrumentationRegistry
import io.github.bitdan.alula.platform.savePicture
import io.github.bitdan.alula.protocol.EntryImage
import io.github.bitdan.alula.ui.ViewedPicture
import io.github.bitdan.alula.ui.saveAlbum
import java.io.ByteArrayOutputStream
import java.util.UUID
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith

@RunWith(AndroidJUnit4::class)
class AlbumDeviceTest {
    @Test fun missingMiddleOriginalKeepsBothNeighborsAndRetryAddsOnlyOneFile() = runBlocking {
        val context = InstrumentationRegistry.getInstrumentation().targetContext
        val resolver = context.contentResolver
        val prefix = UUID.randomUUID().toString().replace("-", "").take(11)
        val originals = (0..2).associate { index ->
            val bitmap = Bitmap.createBitmap(4, 3, Bitmap.Config.ARGB_8888)
            bitmap.eraseColor(0xff000000.toInt() or (255 shl (8 * index)))
            val output = ByteArrayOutputStream()
            check(bitmap.compress(Bitmap.CompressFormat.PNG, 100, output))
            bitmap.recycle()
            "$prefix$index" to output.toByteArray()
        }
        val group = originals.map { (id, bytes) ->
            ViewedPicture("one", EntryImage.Here(id, 4, 3, bytes.size.toLong()))
        }
        val saved = mutableListOf<String>()
        val album = Media.EXTERNAL_CONTENT_URI
        fun files() = checkNotNull(resolver.query(
            album, arrayOf(MediaColumns._ID, MediaColumns.DISPLAY_NAME),
            "${MediaColumns.DISPLAY_NAME} LIKE ?", arrayOf("Alula-$prefix%"), null,
        )).use { cursor ->
            buildList {
                while (cursor.moveToNext()) {
                    add(cursor.getString(1) to ContentUris.withAppendedId(album, cursor.getLong(0)))
                }
            }
        }
        fun verify(expected: List<String>) {
            assertEquals(expected, saved)
            val files = files()
            assertEquals(expected.map { "Alula-$it.png" }.sorted(), files.map { it.first }.sorted())
            for ((name, uri) in files) {
                val id = name.removePrefix("Alula-").removeSuffix(".png")
                assertArrayEquals(originals.getValue(id), checkNotNull(resolver.openInputStream(uri)).use { it.readBytes() })
            }
        }
        suspend fun save(missing: String?) {
            saveAlbum(group.filterNot { it.image.id in saved },
                fetch = { if (it.image.id == missing) null else originals[it.image.id] },
                write = { id, bytes -> savePicture(context, id, bytes) },
                progress = {}, saved = { saved.add(it) })
        }
        check(files().isEmpty())
        try {
            save("${prefix}1")
            verify(listOf("${prefix}0", "${prefix}2"))
            save(null)
            verify(listOf("${prefix}0", "${prefix}2", "${prefix}1"))
        } finally {
            for ((_, uri) in files()) resolver.delete(uri, null, null)
        }
    }
}
