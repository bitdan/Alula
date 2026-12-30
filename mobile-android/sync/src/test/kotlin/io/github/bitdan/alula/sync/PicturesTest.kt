package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.EntryImage
import io.github.bitdan.alula.protocol.FileSegment
import io.github.bitdan.alula.protocol.PictureLoss
import io.github.bitdan.alula.protocol.PictureSize
import io.github.bitdan.alula.protocol.Platform
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.parseJson
import io.github.bitdan.alula.protocol.text
import io.github.bitdan.alula.protocol.toBase64Url
import io.github.bitdan.alula.protocol.writeContent
import kotlinx.serialization.json.JsonElement
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private const val HOST = "192.168.1.20:27866"
private const val KEY = "claude:1"

/** A computer whose conversation has pictures, with the same tests as PicturesTests.swift. */
private class Gallery(val pictures: List<ByteArray>) {
    val world = World()
    val storage = MemoryStorage()
    val id = toBase64Url(world.computerKeys.publicKey)
    lateinit var app: World.App
        private set
    lateinit var paired: PairedComputers
        private set

    /** Those of pictures, in order: the id and the size. */
    val asked = mutableListOf<String>()
    val sent = mutableListOf<JsonElement>()
    var lost: String? = null
    var refuses = false
    var replacement: ByteArray? = null
    var breaksAfter: Int? = null

    /** The most that was on its way without a word from the app. */
    var most = 0L
    private var passed = 0L
    private var told = 0L

    val computer get() = paired.state.value.computers.single().computer

    init {
        world.hosts[HOST] = World.HostState.Answering
        world.onRequest = ::answer
        world.onSegment = { _, segment -> if (segment is FileSegment.Have) told = segment.count }
        val seed = """{"computers":[{"id":"$id","name":"PC","addresses":["$HOST"]}],"selected":"$id"}"""
        storage.stores[null] = mutableMapOf("computers" to seed.toByteArray())
        run()
    }

    fun run() {
        app = world.App()
        paired = PairedComputers(storage, app, Platform.Android, "0.2.0")
        paired.load()
        world.pass()
        computer.openSession(KEY)
        world.pass()
    }

    fun goOffline() {
        world.hosts[HOST] = World.HostState.Refusing
        world.connections.toList().forEach { it.cut() }
        world.pass()
    }

    fun image(index: Int) = EntryImage.Here(sha256(pictures[index]), 4, 3, pictures[index].size.toLong())

    fun get(index: Int, size: PictureSize = PictureSize.Thumb): List<PictureResult> {
        val results = mutableListOf<PictureResult>()
        computer.getPicture(KEY, "e0", image(index), size) { results += it }
        world.pass()
        return results
    }

    private fun answer(from: World.Connection, message: JsonElement) {
        val request = message.fields()
        val args = request["args"].fields()
        fun respond(outcome: String) = from.send(parseJson("""{"t":"res","id":"${request["id"].text()}",$outcome}""".toByteArray()))
        fun reply(data: String) = respond(""""ok":true,"data":$data""")
        when (request["op"].text()) {
            "hello" -> reply(
                """{"protocol":3,"epoch":"e","access":"operate","computer":{"name":"PC"},"images":{"count":6,"bytes":2097152},
                    "sessions":[{"id":"s1","record":"$KEY","title":"t","agent":"claude","state":"idle"}]}""",
            )
            "session.open" -> {
                val images = pictures.indices.joinToString(",") { """{"image":"${image(it).id}","width":4,"height":3,"bytes":${pictures[it].size}}""" }
                reply("""{"gen":"g","rev":1,"reset":true,"more":false,"entries":[{"id":"e0","at":0,"rev":1,"kind":"user","text":"看","images":[$images]}]}""")
            }
            "image.put" -> reply("""{"have":${args["size"]}}""")
            "message.send" -> {
                sent += message
                reply("""{"as":"sent"}""")
            }
            "media.get" -> {
                assertTrue(from.isForFiles)
                assertEquals(listOf("s1", "g", "e0"), listOf("session", "gen", "entry").map { args[it].text() })
                asked += args["image"].text().take(4) + " " + args["size"].text()
                val data = replacement ?: pictures.first { sha256(it) == args["image"].text() }
                when {
                    refuses -> respond(""""ok":false,"error":{"code":"not_found","message":""}""")
                    lost != null -> reply("""{"why":"$lost"}""")
                    else -> {
                        reply("""{"bytes":${data.size},"type":"image/jpeg"}""")
                        for (piece in data.toList().chunked(60_000)) {
                            from.sendSegment(writeContent(piece.toByteArray()))
                            passed += piece.size
                            breaksAfter?.let { if (passed >= it) { breaksAfter = null; return from.cut() } }
                        }
                    }
                }
            }
            else -> reply("{}")
        }
    }

    fun toldAll() = told
}

class PicturesTest {
    @Test
    fun sharesProgressAndChecksOriginalBeforeCaching() {
        val original = ByteArray(150_000) { 7 }
        val gallery = Gallery(listOf(original))
        for (bad in listOf(ByteArray(150_000), ByteArray(1))) {
            gallery.replacement = bad
            assertEquals(listOf(PictureResult.Failed), gallery.get(0, PictureSize.Full))
            assertNull(gallery.computer.keptPicture(gallery.image(0), PictureSize.Full))
        }
        gallery.replacement = null
        val first = mutableListOf<Int>()
        val second = mutableListOf<Int>()
        val results = mutableListOf<PictureResult>()
        fun observe(progress: MutableList<Int>) {
            gallery.computer.getPicture(KEY, "e0", gallery.image(0), PictureSize.Full, {
                progress += it
                if (progress === first && it == 40) observe(second)
            }) { results += it }
        }
        observe(first)
        gallery.world.pass()
        assertEquals(listOf(0, 40, 80, 99), first)
        assertEquals(listOf(40, 80, 99), second)
        val cached = mutableListOf<Int>()
        observe(cached)
        assertTrue(cached.isEmpty())
        assertEquals(3, gallery.asked.size)
        assertEquals(3, results.size)
        results.forEach { assertArrayEquals(original, (it as PictureResult.Got).data) }
    }

    private fun bytes(result: List<PictureResult>) = (result.single() as PictureResult.Got).data

    @Test
    fun fetchesInOneConnectionAndKeepsWhatCame() {
        val large = ByteArray(700_000) { (it % 251).toByte() }
        val gallery = Gallery(listOf(byteArrayOf(1, 2, 3), large, byteArrayOf(4)))
        val results = mutableMapOf<Int, PictureResult>()
        for (index in 0..2) gallery.computer.getPicture(KEY, "e0", gallery.image(index), PictureSize.Thumb) { results[index] = it }
        // Asked for twice at the same time, it comes once.
        gallery.computer.getPicture(KEY, "e0", gallery.image(0), PictureSize.Thumb) { results[3] = it }
        gallery.world.pass()
        assertEquals(3, gallery.asked.size)
        assertArrayEquals(large, (results.getValue(1) as PictureResult.Got).data)
        assertArrayEquals(byteArrayOf(1, 2, 3), (results.getValue(3) as PictureResult.Got).data)
        assertEquals(1, gallery.world.connections.count { it.isForFiles })
        assertTrue("says how far it is", gallery.toldAll() >= 500_000)

        // Offline and after a restart they are still here. What is not says why.
        gallery.goOffline()
        assertArrayEquals(large, bytes(gallery.get(1)))
        assertEquals(listOf(PictureResult.Offline), gallery.get(1, PictureSize.Full))
        gallery.app.kill()
        gallery.run()
        assertArrayEquals(byteArrayOf(4), bytes(gallery.get(2)))
        assertEquals(3, gallery.asked.size)
    }

    @Test
    fun theOneLookedAtComesFirst() {
        val gallery = Gallery(List(8) { byteArrayOf(it.toByte()) })
        for (index in 0..6) gallery.computer.getPicture(KEY, "e0", gallery.image(index), PictureSize.Thumb) {}
        gallery.computer.getPicture(KEY, "e0", gallery.image(7), PictureSize.Full) {}
        gallery.world.pass()
        assertEquals(8, gallery.asked.size)
        assertEquals(gallery.image(7).id.take(4) + " full", gallery.asked.first())
    }

    @Test
    fun missingOriginalNeverUsesThumbnailAndOnlyItNeedsAnotherDownload() {
        val gallery = Gallery(listOf(byteArrayOf(1), byteArrayOf(2), byteArrayOf(3)))
        gallery.replacement = byteArrayOf(9)
        assertArrayEquals(byteArrayOf(9), bytes(gallery.get(1)))
        gallery.replacement = null

        assertArrayEquals(byteArrayOf(1), bytes(gallery.get(0, PictureSize.Full)))
        gallery.lost = "gone"
        assertEquals(listOf(PictureResult.Missing(PictureLoss.Gone)), gallery.get(1, PictureSize.Full))
        assertNull(gallery.computer.keptPicture(gallery.image(1), PictureSize.Full))
        gallery.lost = null
        assertArrayEquals(byteArrayOf(3), bytes(gallery.get(2, PictureSize.Full)))

        val before = gallery.asked.size
        for (index in 0..2) {
            assertArrayEquals(gallery.pictures[index], bytes(gallery.get(index, PictureSize.Full)))
        }
        assertEquals(listOf(gallery.image(1).id.take(4) + " full"), gallery.asked.drop(before))
    }

    @Test
    fun saysWhyAPictureIsNotThere() {
        val gallery = Gallery(listOf(byteArrayOf(1)))
        gallery.lost = "gone"
        assertEquals(listOf(PictureResult.Missing(PictureLoss.Gone)), gallery.get(0))
        gallery.lost = "something new"
        assertEquals(listOf(PictureResult.Missing(PictureLoss.Broken)), gallery.get(0))
        gallery.refuses = true
        assertEquals(listOf(PictureResult.Failed), gallery.get(0))
        gallery.refuses = false
        gallery.lost = null
        assertArrayEquals(byteArrayOf(1), bytes(gallery.get(0)))
    }

    @Test
    fun aBrokenConnectionCanBeTriedAgain() {
        val gallery = Gallery(listOf(ByteArray(200_000)))
        gallery.breaksAfter = 60_000
        assertEquals(listOf(PictureResult.Failed), gallery.get(0))
        assertEquals(200_000, bytes(gallery.get(0)).size)
        // The connection does not stay open for nothing.
        gallery.world.pass(60_000)
        assertEquals(0, gallery.world.connections.count { it.isForFiles })
    }

    @Test
    fun forwardingChecksTheDestinationAndPreservesItsDraft() {
        val photo = byteArrayOf(5, 6, 7)
        val gallery = Gallery(listOf(photo))
        gallery.goOffline()
        val computer = gallery.computer
        val image = PreparedImage(photo, byteArrayOf(9), 4, 3)
        computer.setDraft(KEY, "unfinished")
        computer.addQuote(KEY, "old quote")
        assertTrue(computer.addImages(KEY, listOf(image)))
        val before = computer.state.value.drafts
        assertTrue(!computer.forwardMessage("gone", "text", emptyList()))
        assertTrue(!computer.forwardMessage(KEY, "too many", List(7) { image }))
        assertTrue(!computer.forwardMessage(KEY, "too large", listOf(PreparedImage(ByteArray(2097153), byteArrayOf(9), 4, 3))))
        assertTrue(computer.forwardMessage(KEY, "forwarded", listOf(image)))
        val waiting = computer.state.value.outbox.single()
        assertEquals("forwarded", waiting.text)
        assertEquals(gallery.image(0), waiting.images.single().picture)
        assertEquals(before, computer.state.value.drafts)
    }

    @Test
    fun whatWasSentFromHereNeedsNoWayBack() {
        val photo = ByteArray(50_000) { (it % 7).toByte() }
        val gallery = Gallery(listOf(photo))
        assertTrue(gallery.computer.addImages(KEY, listOf(PreparedImage(photo, byteArrayOf(9), 4, 3))))
        gallery.goOffline()
        gallery.computer.sendDraft(KEY, "看", io.github.bitdan.alula.protocol.Delivery.Queue, "看图")
        val waiting = gallery.computer.state.value.outbox.single().images.single()
        assertEquals(gallery.image(0), waiting.picture)
        assertArrayEquals("while it waits", photo, bytes(gallery.get(0)))
        gallery.world.hosts[HOST] = World.HostState.Answering
        gallery.computer.retryNow()
        gallery.world.pass()
        assertEquals(1, gallery.sent.size)
        assertArrayEquals("once it has arrived", photo, bytes(gallery.get(0)))
        assertArrayEquals(photo, bytes(gallery.get(0, PictureSize.Full)))
        assertEquals(emptyList<String>(), gallery.asked)
    }

    @Test
    fun nothingIsLeftOfAForgottenComputer() {
        val gallery = Gallery(listOf(byteArrayOf(1)))
        gallery.get(0)
        assertTrue(gallery.storage.stores.getValue(gallery.id).keys.any { it.startsWith("picture/") })
        gallery.paired.forget(gallery.id)
        gallery.world.pass()
        assertNull(gallery.storage.stores[gallery.id])
    }

    @Test
    fun theOldestMakeRoom() {
        val store = MemoryStorage().open("x")
        val cache = PictureCache(store, space = 10)
        cache.add("a", PictureSize.Thumb, ByteArray(4))
        cache.add("b", PictureSize.Thumb, ByteArray(4))
        assertEquals(4, cache.read("a", PictureSize.Thumb)?.size)
        cache.add("c", PictureSize.Thumb, ByteArray(4))
        assertNull("not used for the longest time", cache.read("b", PictureSize.Thumb))
        cache.add("d", PictureSize.Full, ByteArray(11))
        assertNull("too large to keep", cache.read("d", PictureSize.Full))

        val again = PictureCache(store, space = 10).also { it.restore() }
        assertEquals(4, again.read("a", PictureSize.Thumb)?.size)
        store.remove("picture/c/thumb")
        assertNull(again.read("c", PictureSize.Thumb))
        assertNull(store.read("picture/b/thumb"))
    }
}
