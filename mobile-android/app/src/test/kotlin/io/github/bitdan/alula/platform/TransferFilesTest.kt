package io.github.bitdan.alula.platform

import io.github.bitdan.alula.protocol.TransferLoss
import io.github.bitdan.alula.sync.FileSource
import io.github.bitdan.alula.sync.Kept
import io.github.bitdan.alula.sync.Taken
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.security.MessageDigest
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

private class Source(val open: () -> InputStream) : FileSource

private const val PLENTY = 1L shl 40

class TransferFilesTest {
    @get:Rule
    val temporary = TemporaryFolder()

    private val waiting = ArrayDeque<() -> Unit>()
    private val published = mutableMapOf<String, ByteArray>()
    private var space = PLENTY
    private var publishes = true

    private val outside = object : TransferOutside {
        override fun open(source: FileSource) = (source as Source).open()

        override fun publish(file: File, name: String): String {
            if (!publishes) throw IOException()
            published[name] = file.readBytes()
            return "place/$name"
        }
    }
    private val folder get() = File(temporary.root, "a/b")
    private val files by lazy { TransferFiles(folder, outside, { waiting += it }, { it() }, { space }) }

    private fun settle() {
        while (waiting.isNotEmpty()) waiting.removeFirst()()
    }

    private fun sum(data: ByteArray) = MessageDigest.getInstance("SHA-256").digest(data).joinToString("") { "%02x".format(it) }

    private fun take(source: FileSource, most: Long = PLENTY): Taken? {
        var taken: Taken? = null
        files.take("../x", source, most) { taken = it }
        settle()
        return taken
    }

    @Test
    fun copiesAndReadsInPieces() {
        val data = ByteArray(700_000) { it.toByte() }
        assertEquals(Taken.Ready(700_000, sum(data)), take(Source { data.inputStream() }))
        val reader = checkNotNull(files.reader("../x"))
        assertArrayEquals(data.copyOfRange(300_000, 365_000), reader.read(300_000, 65_000))
        assertNull(reader.read(699_999, 2))
        reader.close()
        // No name from elsewhere becomes the name of a file.
        assertTrue(folder.list()!!.single().matches(Regex("[0-9a-f]{32}\\.out")))
        files.drop("../x")
        assertNull(files.reader("../x"))
        assertEquals(Taken.Ready(6, sum("文字".toByteArray())), take(files.sourceOf("文字")))
    }

    @Test
    fun saysWhyItCannotCopy() {
        val data = ByteArray(1000)
        assertEquals(Taken.Lost(TransferLoss.TooLarge), take(Source { data.inputStream() }, most = 999))
        assertEquals(Taken.Lost(TransferLoss.Changed), take(Source { throw IOException() }))
        val broken = object : InputStream() {
            override fun read(): Int = throw IOException()
        }
        assertEquals(Taken.Lost(TransferLoss.Changed), take(Source { broken }))
        space = 1000
        assertEquals(Taken.Lost(TransferLoss.NoSpace), take(Source { data.inputStream() }))
        assertEquals(0, folder.list()!!.size)
    }

    @Test
    fun stopsCopyingWhatWasCancelled() {
        var reads = 0
        val endless = object : InputStream() {
            override fun read() = 0

            override fun read(b: ByteArray, off: Int, len: Int): Int {
                reads += 1
                if (reads == 3) files.drop("../x")
                check(reads < 10) { "Goes on" }
                return len
            }
        }
        assertEquals(Taken.Lost(TransferLoss.Other), take(Source { endless }))
        assertEquals(0, folder.list()!!.size)
    }

    @Test
    fun goesOnWithWhatIsThereAndChecksIt() {
        val data = "hello world".toByteArray()
        assertEquals(0, files.have("c1"))
        files.writer("c1")!!.run {
            assertTrue(append(data.copyOf(5)))
            close()
        }
        assertEquals(5, files.have("c1"))
        files.writer("c1")!!.run {
            append(data.copyOfRange(5, data.size))
            close()
        }
        var kept: Kept? = null
        files.keep("c1", "a.txt", sum(data).uppercase()) { kept = it }
        settle()
        assertEquals(Kept.At("place/a.txt"), kept)
        assertArrayEquals(data, published["a.txt"])
        assertEquals(0, files.have("c1"))

        files.writer("c2")!!.close()
        files.keep("c2", "b.txt", sum(data)) { kept = it }
        settle()
        assertEquals(Kept.Lost(TransferLoss.Mismatch), kept)
        assertFalse("b.txt" in published)

        publishes = false
        files.writer("c3")!!.close()
        files.keep("c3", "c.txt", sum(ByteArray(0))) { kept = it }
        settle()
        assertEquals(Kept.Lost(TransferLoss.Unwritable), kept)
    }

    @Test
    fun needsSpaceForTheFileAndItsCopy() {
        space = 64L * 1024 * 1024 + 2000
        assertTrue(files.hasSpace("c1", 1000))
        assertFalse(files.hasSpace("c1", 1001))
        files.writer("c1")!!.run {
            append(ByteArray(500))
            close()
        }
        assertTrue(files.hasSpace("c1", 1250))
    }

    @Test
    fun retainsOnlyTheLocalPreviewOfASentFile() {
        take(files.sourceOf("original"))
        val preview = File(folder, nameOf("../x") + ".jpg")
        preview.writeText("thumbnail")
        files.drop("../x", keepPreview = true)
        assertNull(files.reader("../x"))
        assertEquals(preview.absolutePath, files.sentPreview("../x"))
        files.writer("../x")!!.close()
        files.keepOnly(emptySet(), previews = setOf("../x"))
        assertEquals(preview, folder.listFiles()!!.single())
        files.keepOnly(emptySet())
        assertNull(files.sentPreview("../x"))
    }

    @Test
    fun deletesWhatBelongsToNothing() {
        for (item in listOf("a", "b")) files.writer(item)!!.close()
        files.keepOnly(setOf("a"))
        assertEquals(1, folder.list()!!.size)
        files.destroy()
        assertFalse(folder.exists())
    }
}
