package io.github.bitdan.alula.sync

import io.github.bitdan.alula.notify.InView
import io.github.bitdan.alula.notify.NoticeSink
import io.github.bitdan.alula.notify.Notifier
import io.github.bitdan.alula.notify.ReceivedNotice
import io.github.bitdan.alula.notify.SessionNotice
import io.github.bitdan.alula.notify.SessionPlace
import io.github.bitdan.alula.protocol.FileSegment
import io.github.bitdan.alula.protocol.Platform
import io.github.bitdan.alula.protocol.TransferContent
import io.github.bitdan.alula.protocol.TransferLoss
import io.github.bitdan.alula.protocol.TransferState
import io.github.bitdan.alula.protocol.count
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.parseJson
import io.github.bitdan.alula.protocol.text
import io.github.bitdan.alula.protocol.textOrNull
import io.github.bitdan.alula.protocol.toBase64Url
import io.github.bitdan.alula.protocol.writeContent
import io.github.bitdan.alula.protocol.writeHave
import java.time.ZoneId
import kotlinx.serialization.json.JsonElement
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private const val HOST = "192.168.1.20:27866"

/** A computer that sends and takes files the way the protocol says, with the same tests as TransfersTests.swift. */
private class Desk(var canTransfer: Boolean = true) {
    val world = World()
    private val storage = MemoryStorage()
    val id = toBase64Url(world.computerKeys.publicKey)
    lateinit var app: World.App
        private set
    lateinit var paired: PairedComputers
        private set
    private val chats = mutableListOf<World.Connection>()

    /** Its list, the oldest first, as JSON without the state. */
    val items = linkedMapOf<String, Entry>()
    val requests = mutableListOf<String>()
    val downloadOffsets = mutableListOf<Int>()

    /** Refuses to take more. */
    var isFull = false
    var ignoreFinish = false

    /** Hangs up once this many bytes of a file have gone one way or the other. */
    var breaksAfter: Int? = null
    var refusesWith: String? = null

    var clock = 1_798_000_000_000L
    val sequences = mutableMapOf<String, Long>()
    val received = mutableMapOf<String, ByteArray>()

    class Entry(val head: String, val content: ByteArray?, val isIncoming: Boolean, var state: String = "waiting", var why: String? = null) {
        var have = 0
    }

    val computer get() = paired.state.value.computers.single().computer
    val transfers get() = computer.transfers
    val records get() = transfers.state.value.records
    val files get() = storage.fileStores.getValue(id)

    init {
        world.hosts[HOST] = World.HostState.Answering
        world.onRequest = ::answer
        world.onSegment = ::take
        val seed = """{"computers":[{"id":"$id","name":"PC","addresses":["$HOST"]}],"selected":"$id"}"""
        storage.stores[null] = mutableMapOf("computers" to seed.toByteArray())
        run()
    }

    fun run() {
        app = world.App()
        paired = PairedComputers(storage, app, Platform.Android, "0.2.0")
        paired.load()
        world.pass()
    }

    fun restartApp() {
        app.kill()
        chats.clear()
        world.pass()
        run()
    }

    fun goOffline() {
        world.hosts[HOST] = World.HostState.Refusing
        world.connections.toList().forEach { it.cut() }
        chats.clear()
        world.pass()
    }

    fun comeBack() {
        world.hosts[HOST] = World.HostState.Answering
        computer.retryNow()
        world.pass()
    }

    /** Lets what takes time on the device happen, too. */
    fun settle(milliseconds: Long = 0) {
        repeat(4) {
            files.settle()
            world.pass(milliseconds)
        }
    }

    fun state(id: String) = records.single { it.id == id }.state

    // --- The computer

    fun offerText(id: String, text: String) = add(id, Entry(""""text":"$text"""", null, isIncoming = false))

    fun offerFile(id: String, name: String, data: ByteArray, sum: String = sha256(data)) =
        add(id, Entry(""""name":${kotlinx.serialization.json.JsonPrimitive(name)},"size":${data.size},"sha256":"$sum"""", data, isIncoming = false))

    private fun add(id: String, entry: Entry) {
        items[id] = entry
        tellAll(id)
        world.pass()
    }

    fun end(id: String, state: String) {
        items.getValue(id).state = state
        tellAll(id)
        world.pass()
    }

    private fun json(id: String): String {
        val entry = items.getValue(id)
        val (from, to) = if (entry.isIncoming) "me" to "computer" else "computer" to "me"
        val seq = ""","seq":${sequences[id] ?: (items.keys.indexOf(id) + 1L)}"""
        val why = entry.why?.let { ""","why":"$it"""" }.orEmpty()
        return """{"item":"$id","from":{"kind":"$from"},"to":{"kind":"$to"},"at":$clock,${entry.head},"have":${entry.have},"state":"${entry.state}"$why$seq}"""
    }

    private fun event(id: String) = parseJson("""{"t":"event","event":"transfers","data":{"items":[${json(id)}]}}""".toByteArray())

    private fun tellAll(id: String) = chats.forEach { it.send(event(id)) }

    private fun answer(from: World.Connection, message: JsonElement) {
        val request = message.fields()
        val op = request["op"].text()
        val args = request["args"].fields()
        val item = args["item"].text()
        if (op != "ping") requests += if (item.isEmpty()) op else "$op $item"
        fun reply(data: String) = from.send(parseJson("""{"t":"res","id":"${request["id"].text()}","ok":true,"data":$data}""".toByteArray()))
        fun refuse(code: String) =
            from.send(parseJson("""{"t":"res","id":"${request["id"].text()}","ok":false,"error":{"code":"$code","message":""}}""".toByteArray()))
        fun replyItem() = if (item in items) reply("""{"item":${json(item)}}""") else refuse("not_found")
        when (op) {
            "ping" -> reply("{}")
            "hello" -> {
                assertEquals("true", args["transfer"].toString())
                chats += from
                val limits = if (canTransfer) ""","transfer":{"bytes":1000000,"text":20,"window":600000}""" else ""
                reply("""{"protocol":3,"epoch":"e","access":"read","computer":{"name":"PC"},"sessions":[]$limits}""")
                if (canTransfer) items.filter { it.value.state == "waiting" }.keys.forEach { from.send(event(it)) }
            }
            "transfer.list" -> {
                val all = items.keys.reversed().let { ids -> args["before"].textOrNull()?.let { ids.drop(ids.indexOf(it) + 1) } ?: ids }
                reply("""{"items":[${all.take(2).joinToString(",") { json(it) }}],"more":${all.size > 2}}""")
            }
            "transfer.text" -> {
                items.getOrPut(item) { Entry(""""text":${args["text"]}""", null, isIncoming = true, state = "done") }
                replyItem()
            }
            "transfer.offer" -> {
                if (isFull) return refuse("not_possible")
                items.getOrPut(item) {
                    val head = """"name":${args["name"]},"size":${args["size"]},"sha256":${args["sha256"]}"""
                    Entry(head, ByteArray(args["size"].count().toInt()), isIncoming = true, if (refusesWith == null) "waiting" else "failed", refusesWith)
                }
                // The event may well be faster than the answer.
                tellAll(item)
                replyItem()
            }
            "transfer.cancel", "transfer.finish" -> {
                if (ignoreFinish && op == "transfer.finish") return
                items[item]?.takeIf { it.state == "waiting" }?.let {
                    it.why = args["why"].textOrNull()
                    it.state = if (op == "transfer.cancel") "cancelled" else if (it.why == null) "done" else "failed"
                }
                replyItem()
            }
            "transfer.put" -> {
                val entry = items[item] ?: return refuse("not_found")
                if (entry.state != "waiting") return refuse("already_handled")
                putting = item
                reply("""{"have":${entry.have}}""")
                if (entry.content?.size == 0) landed(from, item)
            }
            "transfer.get" -> {
                val entry = items[item] ?: return refuse("not_found")
                if (entry.state != "waiting") return refuse("already_handled")
                val at = args["at"].count().toInt()
                downloadOffsets += at
                reply("""{"have":$at}""")
                give(from, checkNotNull(entry.content), at)
            }
            else -> refuse("unknown_op")
        }
    }

    private var putting = ""

    /** Like the real one, it does not send more than the window without an answer. */
    private var gives: ByteArray = ByteArray(0)
    private var given = 0

    private fun give(to: World.Connection, content: ByteArray, at: Int, told: Int = at) {
        gives = content
        given = at
        while (given < content.size && given - told < 600_000) {
            if (breaksAfter?.let { given >= it } == true) {
                breaksAfter = null
                return to.cut()
            }
            val end = minOf(given + 30_000, content.size)
            to.sendSegment(writeContent(content.copyOfRange(given, end)))
            given = end
        }
    }

    private fun take(from: World.Connection, segment: FileSegment) {
        when (segment) {
            is FileSegment.Have -> give(from, gives, given, segment.count.toInt())
            is FileSegment.Content -> {
                val entry = items.getValue(putting)
                val whole = received.getOrDefault(putting, ByteArray(0)) + segment.data
                received[putting] = whole
                entry.have = whole.size
                if (breaksAfter?.let { whole.size >= it } == true) {
                    breaksAfter = null
                    return from.cut()
                }
                from.sendSegment(writeHave(whole.size.toLong()))
                if (whole.size == entry.content?.size) landed(from, putting)
            }
        }
    }

    private fun landed(from: World.Connection, item: String) {
        items.getValue(item).state = "done"
        from.send(event(item))
        tellAll(item)
    }
}

class TransfersTest {
    @Test
    fun localFifoSurvivesRollbackRestartAndOutOfOrderAcknowledgements() {
        val desk = Desk()
        desk.goOffline()
        desk.transfers.sendText("first", "x.txt")
        desk.world.wallShift -= 60_000
        desk.transfers.sendText("second", "x.txt")
        desk.transfers.sendText("third", "x.txt")
        desk.restartApp()
        assertEquals(listOf("first", "second", "third"), desk.records.map { (it.item.content as TransferContent.Text).text })
        val (first, second, third) = desk.records
        desk.transfers.received(listOf(second.item.copy(seq = 3, state = TransferState.Done)))
        assertEquals(listOf(second.id, first.id, third.id), desk.records.map { it.id })

        desk.sequences[first.id] = 1
        desk.sequences[third.id] = 5
        desk.comeBack()
        assertEquals(listOf(1L, 3L, 5L), desk.records.map { it.item.seq })
        assertTrue(desk.records.all { it.isKnown && it.state == TransferState.Done })
        desk.goOffline()
        desk.restartApp()
        assertEquals(listOf(first.id, second.id, third.id), desk.records.map { it.id })
        assertEquals(listOf(1L, 3L, 5L), desk.records.map { it.item.seq })
    }

    @Test
    fun ignoresMissingSequencesAndOrdersReplays() {
        val desk = Desk()
        desk.goOffline()
        desk.transfers.sendText("text", "x.txt")
        val base = desk.records.single().item.copy(state = TransferState.Done)
        val earlier = base.copy(id = "z", seq = 7)
        desk.transfers.received(listOf(base.copy(id = "invalid"), base.copy(seq = 8), earlier, earlier))
        assertEquals(listOf("z", base.id), desk.records.map { it.id })
        assertEquals(listOf(7L, 8L), desk.records.map { it.item.seq })
    }

    @Test
    fun retriesOnlyTheReceiptAfterRestartAndReplays() {
        val desk = Desk()
        desk.ignoreFinish = true
        desk.offerText("c1", "received")
        desk.end("c1", "waiting")
        assertEquals(1, desk.requests.count { it == "transfer.finish c1" })
        desk.goOffline()
        desk.restartApp()
        assertEquals(TransferState.Done, desk.records.single().state)
        desk.ignoreFinish = false
        desk.comeBack()
        assertEquals("done", desk.items.getValue("c1").state)

        desk.end("c1", "waiting")
        assertEquals("done", desk.items.getValue("c1").state)
        assertEquals(1, desk.transfers.state.value.received.size)
        assertTrue("transfer.cancel c1" !in desk.requests)
    }

    @Test
    fun staleEventsDoNotCancelSentText() {
        val desk = Desk()
        desk.transfers.sendText("sent", "x.txt")
        desk.world.pass()
        val id = desk.records.single().id
        desk.end(id, "waiting")
        assertEquals(TransferState.Done, desk.records.single().state)
        assertTrue("transfer.cancel $id" !in desk.requests)
        assertTrue("transfer.finish $id" !in desk.requests)
    }

    @Test
    fun tellsOnceWhatArrivedUntilItIsSeen() {
        val desk = Desk()
        val sink = object : NoticeSink {
            val told = mutableListOf<ReceivedNotice>()
            var shown = 0

            override fun show(notice: SessionNotice) = Unit

            override fun withdraw(place: SessionPlace) = Unit

            override fun show(notice: ReceivedNotice) {
                told += notice
                shown = notice.count
            }

            override fun withdrawReceived(computer: String) {
                shown = 0
            }
        }
        val notifier = Notifier(desk.paired, sink)
        desk.paired.watcher = notifier
        desk.offerText("a", "seen in the list")
        assertEquals(0, sink.told.size)
        notifier.setInView(InView.Nothing)
        assertEquals(0, sink.told.size)
        desk.offerText("b", "one") // Same millisecond as a.
        desk.clock -= 60_000
        desk.offerText("c", "two")
        // The list was in front when the first one came, but the chat with the computer was not.
        assertEquals(listOf(2, 3), sink.told.map { it.count })
        assertEquals(TransferContent.Text("two"), sink.told.last().latest)
        notifier.setInView(InView.Chat(desk.id))
        assertEquals(0, sink.shown)
        desk.paired.markReceivedSeen(desk.id)
        notifier.setInView(InView.Nothing)
        desk.paired.changeSettings { it.copy(notifiesReceived = false) }
        desk.offerText("d", "quiet")
        desk.paired.changeSettings { it.copy(notifiesReceived = true) }
        desk.offerText("e", "loud")
        assertEquals(listOf(2, 3, 2), sink.told.map { it.count })
        assertEquals(TransferContent.Text("loud"), sink.told.last().latest)
        desk.end("e", "waiting")
        assertEquals(3, sink.told.size)

        desk.goOffline()
        desk.restartApp()
        val seen = desk.paired.state.value.seenReceived.getValue(desk.id)
        assertEquals(2, desk.records.count { it.isReceived && it.receivedOrder > seen })
        desk.paired.markReceivedSeen(desk.id)
        assertEquals(desk.records.maxOf { it.receivedOrder }, desk.paired.state.value.seenReceived[desk.id])
    }

    @Test
    fun textGoesBothWaysAndIsKeptWhileOffline() {
        val desk = Desk()
        desk.transfers.sendText("会议室改到 302", "x.txt")
        desk.world.pass()
        val sent = desk.records.single()
        assertEquals(TransferState.Done, sent.state)
        assertEquals("done", desk.items.getValue(sent.id).state)

        desk.offerText("c1", "收到")
        assertEquals(TransferState.Done, desk.state("c1"))
        assertEquals("done", desk.items.getValue("c1").state)

        desk.goOffline()
        desk.transfers.sendText("晚点到", "x.txt")
        val waiting = desk.records.last()
        assertEquals(TransferState.Waiting, waiting.state)
        // Closing the app loses nothing.
        desk.restartApp()
        assertEquals(TransferState.Waiting, desk.state(waiting.id))
        desk.comeBack()
        assertEquals(TransferState.Done, desk.state(waiting.id))
        assertEquals(3, desk.items.size)
    }

    @Test
    fun aFileIsCopiedSentAndTheCopyDeleted() {
        val desk = Desk()
        val data = random(700_000)
        desk.transfers.sendFile("照片/IMG 1.jpg", Bytes(data), data.size.toLong())
        assertTrue(desk.records.single().isPreparing)
        desk.world.pass()
        assertTrue("Not before its sum is known", desk.items.isEmpty())
        desk.settle()
        val record = desk.records.single()
        assertEquals(TransferState.Done, record.state)
        assertEquals("IMG 1.jpg", (record.item.content as TransferContent.File).name)
        assertArrayEquals(data, desk.received[record.id])
        assertTrue(desk.files.copies.isEmpty())
        assertEquals(false, desk.transfers.state.value.isMoving)
        assertNull(record.place)
        assertEquals("preview/${record.id}.jpg", record.sentPreview)
        desk.settle(1000)
        desk.restartApp()
        assertEquals(record.sentPreview, desk.records.single().sentPreview)
    }

    @Test
    fun cancellingDuringCopyRemovesThePreview() {
        val desk = Desk()
        desk.transfers.sendFile("a.jpg", Bytes(random(100)), null)
        val id = desk.records.single().id
        desk.transfers.cancel(id)
        desk.settle()
        assertNull(desk.files.sentPreview(id))
        assertNull(desk.records.single().sentPreview)
        assertTrue(desk.files.copies.isEmpty())
    }

    @Test
    fun previewsWhileMovingNeverBecomeAvailableFiles() {
        val desk = Desk()
        val data = random(900_000)
        desk.breaksAfter = 300_000
        desk.transfers.sendFile("a.jpg", Bytes(data), null)
        desk.settle()
        val outgoing = desk.records.single()
        assertEquals(TransferState.Waiting, outgoing.state)
        assertEquals("preview/${outgoing.id}.jpg", outgoing.sentPreview)
        desk.transfers.cancel(outgoing.id)
        desk.settle()
        assertNull(desk.records.single().sentPreview)

        desk.breaksAfter = 300_000
        desk.offerFile("photo", "b.JPEG", data)
        val incoming = desk.records.single { it.id == "photo" }
        assertNull(incoming.place)
        assertEquals("part/photo", incoming.partialPhoto?.path)
        assertEquals(32_768, incoming.copy(item = incoming.item.copy(have = 61_000)).partialPhoto?.count)
        assertEquals(524_288, incoming.copy(item = incoming.item.copy(have = Long.MAX_VALUE)).partialPhoto?.count)
        val large = TransferContent.File("large.jpg", 5_000_000, "")
        assertEquals(2_097_152, incoming.copy(item = incoming.item.copy(content = large, have = 4_000_000)).partialPhoto?.count)
        assertNull(incoming.copy(item = incoming.item.copy(have = 100)).partialPhoto)
        desk.settle(1000)
        val complete = desk.records.single { it.id == "photo" }
        assertNull(complete.partialPhoto)
        assertEquals("b.JPEG", complete.place)
        assertArrayEquals(data, desk.files.kept["b.JPEG"])
    }

    @Test
    fun reconnectAcrossTimeZonesKeepsTheDownloadAndItsTimestamp() {
        val desk = Desk()
        val data = random(900_000)
        desk.clock = 1_767_283_200_000L
        desk.breaksAfter = 300_000
        desk.offerFile("c1", "report.bin", data)
        desk.goOffline()
        val offset = desk.files.parts.getValue("c1").size
        assertTrue(offset in 1 until data.size)
        val at = desk.records.single().item.at
        val shanghai = ZoneId.of("Asia/Shanghai")
        assertEquals("2026-01-02", transferDivider(at, null, shanghai))
        assertEquals("00:00", transferClock(at, shanghai))

        desk.comeBack()
        desk.settle(1000)
        val record = desk.records.single()
        assertEquals("c1", record.id)
        assertEquals(TransferState.Done, record.state)
        assertEquals(at, record.item.at)
        val utc = ZoneId.of("UTC")
        assertEquals("2026-01-01", transferDivider(record.item.at, null, utc))
        assertEquals("16:00", transferClock(record.item.at, utc))
        assertEquals(listOf(0, offset), desk.downloadOffsets)
        assertArrayEquals(data, desk.files.kept["report.bin"])
    }

    @Test
    fun filesGoOnWhereTheyStopped() {
        val desk = Desk()
        val data = random(900_000)
        desk.breaksAfter = 300_000
        desk.transfers.sendFile("a.bin", Bytes(data), null)
        desk.settle()
        val id = desk.records.single().id
        assertEquals(TransferState.Waiting, desk.state(id))
        assertTrue(desk.received.getValue(id).size in 300_000 until data.size)
        desk.settle(1000)
        assertEquals(TransferState.Done, desk.state(id))
        assertArrayEquals(data, desk.received[id])

        desk.breaksAfter = 300_000
        desk.offerFile("c1", "b.bin", data)
        assertTrue(desk.files.parts.getValue("c1").size in 1 until data.size)
        // The rest comes in another run of the app.
        desk.restartApp()
        desk.settle(1000)
        assertArrayEquals(data, desk.files.kept["b.bin"])
        assertEquals("done", desk.items.getValue("c1").state)
        assertEquals(TransferState.Done, desk.state("c1"))
        assertEquals("b.bin", desk.records.single { it.id == "c1" }.place)
    }

    @Test
    fun whatArrivedIsNotFetchedAgainWhenTheComputerDidNotHearOfIt() {
        val desk = Desk()
        desk.offerFile("c1", "../../a:b.txt", "hello".toByteArray())
        desk.goOffline()
        desk.files.settle()
        assertEquals("a_b.txt", desk.records.single().place)
        assertEquals(TransferState.Done, desk.state("c1"))
        desk.requests.clear()
        desk.comeBack()
        assertEquals("done", desk.items.getValue("c1").state)
        assertTrue(desk.requests.none { it.startsWith("transfer.get") })
    }

    @Test
    fun whatCannotBeTakenIsRefusedWithAReason() {
        val desk = Desk()
        desk.offerFile("c1", "a.txt", "hello".toByteArray(), sum = "0".repeat(64))
        desk.settle()
        assertEquals("mismatch", desk.items.getValue("c1").why)
        assertEquals(TransferLoss.Mismatch, desk.records.last().item.loss)
        assertTrue(desk.files.kept.isEmpty())

        desk.files.space = 3
        desk.offerFile("c2", "b.txt", "hello".toByteArray())
        assertEquals("no_space", desk.items.getValue("c2").why)
        desk.files.space = 100
        desk.files.canWrite = false
        desk.offerFile("c3", "c.txt", "hello".toByteArray())
        assertEquals("unwritable", desk.items.getValue("c3").why)
        assertEquals(TransferState.Failed, desk.state("c3"))
    }

    @Test
    fun theComputerMayRefuseToo() {
        val desk = Desk()
        desk.refusesWith = "no_folder"
        desk.transfers.sendFile("a.txt", Bytes("a".toByteArray()), 1)
        desk.settle()
        assertEquals(TransferLoss.NoFolder, desk.records.last().item.loss)
        assertTrue("It was the computer", desk.records.last().isKnown)
        assertTrue(desk.files.copies.isEmpty())

        desk.transfers.sendFile("big.iso", Bytes(ByteArray(0)), 1_000_001)
        assertEquals(TransferLoss.TooLarge, desk.records.last().item.loss)
        // Nobody knew the size before.
        desk.transfers.sendFile("big.iso", Bytes(ByteArray(1_000_001)), null)
        desk.settle()
        assertEquals(TransferLoss.TooLarge, desk.records.last().item.loss)
    }

    @Test
    fun aFullListWaitsForItsTurn() {
        val desk = Desk()
        desk.offerText("c1", "received")
        desk.isFull = true
        desk.transfers.sendFile("a.txt", Bytes("a".toByteArray()), 1)
        desk.settle()
        // Replaying an old receipt does not free another slot.
        desk.end("c1", "done")
        assertEquals(TransferState.Waiting, desk.records.last().state)
        assertEquals(1, desk.requests.count { it.startsWith("transfer.offer") })
        desk.isFull = false
        desk.goOffline()
        desk.comeBack()
        desk.settle()
        assertEquals(TransferState.Done, desk.records.last().state)
    }

    @Test
    fun cancellingIsHeardOnBothSides() {
        val desk = Desk()
        desk.breaksAfter = 100_000
        desk.transfers.sendFile("a.bin", Bytes(random(500_000)), null)
        desk.settle()
        val id = desk.records.single().id
        desk.transfers.cancel(id)
        desk.world.pass(60_000)
        assertEquals("cancelled", desk.items.getValue(id).state)
        assertEquals(TransferState.Cancelled, desk.state(id))
        assertTrue(desk.files.copies.isEmpty())

        // Nobody could hear it at the time.
        desk.breaksAfter = 100_000
        desk.offerFile("c1", "b.bin", random(500_000))
        desk.goOffline()
        desk.transfers.cancel("c1")
        assertTrue(desk.files.parts.isEmpty())
        desk.comeBack()
        assertEquals("cancelled", desk.items.getValue("c1").state)

        // On the computer, in the middle of it.
        desk.breaksAfter = 100_000
        desk.offerFile("c2", "c.bin", random(500_000))
        desk.end("c2", "cancelled")
        assertEquals(TransferState.Cancelled, desk.state("c2"))
        assertTrue(desk.files.parts.isEmpty())
    }

    @Test
    fun hearsWhatEndedWhileItWasAway() {
        val desk = Desk()
        desk.breaksAfter = 100_000
        desk.offerFile("c1", "a.bin", random(500_000))
        desk.goOffline()
        desk.items.getValue("c1").state = "expired"
        desk.sequences["c1"] = 1
        for (at in 1..5) {
            val id = "t${6 - at}"
            desk.sequences[id] = at + 1L
            desk.items[id] = Desk.Entry(""""text":"$at"""", null, isIncoming = false, state = "done")
        }
        desk.comeBack()
        assertEquals(TransferState.Expired, desk.state("c1"))
        assertEquals(listOf("c1", "t5", "t4", "t3", "t2", "t1"), desk.records.map { it.id })

        // One that the computer has forgotten is sent again.
        desk.breaksAfter = 100_000
        desk.transfers.sendFile("b.bin", Bytes(random(300_000)), null)
        desk.settle()
        val id = desk.records.last { !it.item.isIncoming }.id
        desk.goOffline()
        desk.items.clear()
        desk.received.clear()
        desk.comeBack()
        desk.settle(2000)
        assertEquals("done", desk.items.getValue(id).state)
    }

    @Test
    fun givesUpAfterAWeek() {
        val desk = Desk()
        desk.goOffline()
        desk.transfers.sendFile("a.txt", Bytes("a".toByteArray()), 1)
        desk.files.settle()
        desk.world.pass(7 * 24 * 60 * 60 * 1000L)
        desk.restartApp()
        assertEquals(TransferState.Expired, desk.records.single().state)
        assertTrue(desk.files.copies.isEmpty())
    }

    @Test
    fun noRequestsWithoutTransferCapability() {
        val desk = Desk(canTransfer = false)
        assertTrue(desk.transfers.state.value.isTransferDisabled)
        desk.transfers.sendText("留着", "x.txt")
        desk.world.pass()
        assertEquals(listOf("hello"), desk.requests)
        assertEquals(TransferState.Waiting, desk.records.single().state)
        // After an update there.
        desk.canTransfer = true
        desk.goOffline()
        assertEquals(false, desk.transfers.state.value.isTransferDisabled)
        desk.comeBack()
        assertEquals(TransferState.Done, desk.records.single().state)
    }

    @Test
    fun longTextBecomesAFileAndEmptyFilesWork() {
        val desk = Desk()
        desk.transfers.sendText("一二三四五六七八", "文字.txt")
        desk.settle()
        val record = desk.records.single()
        assertEquals("文字.txt", (record.item.content as TransferContent.File).name)
        assertEquals("一二三四五六七八", desk.received.getValue(record.id).decodeToString())
        desk.transfers.sendFile("空的", Bytes(ByteArray(0)), 0)
        desk.settle()
        assertEquals(TransferState.Done, desk.records.last().state)
        desk.offerFile("c1", "empty", ByteArray(0))
        desk.settle()
        assertArrayEquals(ByteArray(0), desk.files.kept["empty"])
        assertNull(desk.items.getValue("c1").why)
        assertEquals("done", desk.items.getValue("c1").state)
    }

    @Test
    fun manyFilesShareAConnectionAndForgettingDeletesThem() {
        val desk = Desk()
        repeat(3) { desk.offerFile("c$it", "$it.txt", byteArrayOf(it.toByte())) }
        repeat(6) { desk.settle() }
        assertEquals(3, desk.files.kept.size)
        assertEquals("One for conversations, one for files", 2, desk.world.connections.size)
        desk.world.pass(60_000)
        assertEquals("It is closed when idle", 1, desk.world.connections.size)
        desk.offerFile("c9", "x.bin", random(10))
        val files = desk.files
        desk.paired.forget(desk.id)
        files.settle()
        assertTrue(files.parts.isEmpty() && files.copies.isEmpty())
    }

    @Test
    fun namesFromElsewhereStayInTheirFolder() {
        val names = mapOf(
            "报价.pdf" to "报价.pdf",
            "../../etc/passwd" to "passwd",
            "C:\\Users\\a\\b.txt" to "b.txt",
            "a/b/" to "b",
            ".." to "file",
            "" to "file",
            " . " to "file",
            ".hidden" to "hidden",
            "a:b*c?.txt" to "a_b_c_.txt",
            "photo\u202Egpj.exe" to "photogpj.exe",
            "line\nbreak\u0000.txt" to "linebreak.txt",
            "trailing. . " to "trailing",
        )
        for ((given, expected) in names) assertEquals(expected, safeFileName(given))
        val long = safeFileName("长".repeat(200) + ".pdf")
        assertTrue(long.endsWith("长.pdf") && long.toByteArray().size <= 200)
        assertTrue(safeFileName("😀".repeat(100)).toByteArray().size <= 200)
    }
}
