package io.github.bitdan.alula.ui

import io.github.bitdan.alula.protocol.EntryImage
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class AlbumTest {
    private fun image(id: String, width: Int = 100) = EntryImage.Here(id, width, 100, 1L)

    @Test fun rowsKeepOrderAndBoundExtremeRatios() {
        val images = listOf(image("wide", 9999), image("tall", 1), image("square"), EntryImage.Coming(null, null))
        for (count in 0..12) {
            val rows = albumRows(List(count) { images[it % images.size] })
            assertEquals((0 until count).toList(), rows.flatMap { row ->
                if (row.second == null) listOf(row.start) else listOf(row.start, row.start + 1)
            })
            assertTrue(rows.all { it.aspect in 1.1f..3.5f })
        }
        val rows = albumRows(images.take(3))
        assertEquals(null, rows.first().second)
        assertTrue(rows.last().first < rows.last().second!!)
    }

    @Test fun saveOnlyThisEntryAndRetryOnlyFailures() = runBlocking {
        val all = listOf("a", "a", "b", "c").map { ViewedPicture("one", image(it)) } + ViewedPicture("two", image("d"))
        val originals = albumOriginals(all, "one")
        val saved = mutableListOf<String>()
        val progress = mutableListOf<Int>()
        val writes = mutableListOf<String>()
        saveAlbum(originals, { if (it.image.id == "b") null else byteArrayOf(1) },
            { id, _ -> writes.add(id); id != "a" }, { progress.add(it) }, { saved.add(it) })
        assertEquals(listOf(1, 2, 3), progress)
        assertEquals(listOf("a", "c"), writes)
        assertEquals(listOf("c"), saved)
        saveAlbum(originals.filterNot { it.image.id in saved }, { byteArrayOf(1) },
            { _, _ -> true }, {}, { saved.add(it) })
        assertEquals(listOf("c", "a", "b"), saved)
    }
}
