package io.github.bitdan.alula.sync

import io.github.bitdan.alula.connection.Cancellable
import io.github.bitdan.alula.connection.ConnectionTools
import io.github.bitdan.alula.connection.FileMover
import io.github.bitdan.alula.connection.FileReader
import io.github.bitdan.alula.connection.FileWriter
import io.github.bitdan.alula.connection.MoveEnd
import io.github.bitdan.alula.connection.Reply
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.RemoteOperation
import io.github.bitdan.alula.protocol.TransferContent
import io.github.bitdan.alula.protocol.TransferItem
import io.github.bitdan.alula.protocol.TransferLimits
import io.github.bitdan.alula.protocol.TransferLoss
import io.github.bitdan.alula.protocol.TransferPlace
import io.github.bitdan.alula.protocol.TransferState
import io.github.bitdan.alula.protocol.decodeTransferItem
import io.github.bitdan.alula.protocol.decodeTransferPage
import io.github.bitdan.alula.protocol.decodeTransferred
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.flag
import io.github.bitdan.alula.protocol.list
import io.github.bitdan.alula.protocol.numberOrNull
import io.github.bitdan.alula.protocol.textOrNull
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive

/** Something the user chose to send. Only the [FileStore] knows how to read it. */
public interface FileSource

public sealed interface Taken {
    public data class Ready(val size: Long, val sha256: String) : Taken

    public data class Lost(val loss: TransferLoss) : Taken
}

public sealed interface Kept {
    /** [place] is how the system finds it again. */
    public data class At(val place: String) : Kept

    public data class Lost(val loss: TransferLoss) : Kept
}

/**
 * The files of one computer: copies of what waits to be sent, and what has arrived in part. They can be
 * large, so they are only ever read and written piece by piece. An item is any text, and not safe as a name.
 */
public interface FileStore {
    /**
     * Copies [source], which may be gone by the time the computer can be reached. Takes a while, so it is
     * done elsewhere, and [onEnd] is called after this has returned.
     */
    public fun take(item: String, source: FileSource, most: Long, name: String = "", onEnd: (Taken) -> Unit)

    /** Text that is too long to be sent as such. */
    public fun sourceOf(text: String): FileSource

    /** The copy of what is sent. Null when it is gone. */
    public fun reader(item: String): FileReader?

    /** How much of what is received is already here. */
    public fun have(item: String): Long

    /** Null when nothing can be written. */
    public fun writer(item: String): FileWriter?

    /** Whether all of an incoming file fits on the device. */
    public fun hasSpace(item: String, size: Long): Boolean

    /** Checks what has arrived, and only then gives it a name and puts it where the user finds it. Like [take], done elsewhere. */
    public fun keep(item: String, name: String, sha256: String, onEnd: (Kept) -> Unit)

    /** Deletes the copy, or the part that is here. Not what was kept. */
    public fun drop(item: String, keepPreview: Boolean = false)

    /** Deletes what belongs to none of these. */
    public fun keepOnly(items: Set<String>, previews: Set<String> = emptySet())

    public fun incomingPath(item: String): String

    public fun sentPreview(item: String): String?

    public fun destroy()
}

public data class TransferRecord(
    val item: TransferItem,
    /** The computer has it on its list. */
    val isKnown: Boolean = true,
    /** Still being copied, so nothing is sent yet. */
    val isPreparing: Boolean = false,
    /** Where a received file is. For a received text just not null. The computer may not have heard of it yet. */
    val place: String? = null,
    /** Local thumbnail only. Never persisted or used as the original file. */
    val sentPreview: String? = null,
    internal val part: String? = null,
    internal val receipt: Long? = null,
) {
    public val id: String get() = item.id

    public val isReceived: Boolean get() = item.isIncoming && state == TransferState.Done

    /** Local read cursor. Before receipts were numbered, the computer's timestamp was the cursor. */
    public val receivedOrder: Long get() = receipt ?: item.at

    /** As it is for this device: what is here has arrived, whether the computer knows or not. */
    public val state: TransferState get() = if (place != null && !item.state.isOver) TransferState.Done else item.state
}

public data class TransfersState(
    /** The oldest first. */
    val records: List<TransferRecord> = emptyList(),
    /** Null until the computer has said so. */
    val limits: TransferLimits? = null,
    /** The computer is there, and does not know how to send and take files. */
    val isTransferDisabled: Boolean = false,
    /** A file is on its way right now. */
    val isMoving: Boolean = false,
) {
    /** What has arrived from the computer. */
    public val received: List<TransferRecord> get() = records.filter { it.isReceived }

    public val moving: List<TransferRecord> get() = records.filter { it.state == TransferState.Moving }

    public val unfinished: Int get() = records.count { !it.state.isOver && it.state != TransferState.Unknown }
}

/** What a computer takes, as long as it has not said so itself. */
private val USUAL_LIMITS = TransferLimits(2L * 1024 * 1024 * 1024, 64 * 1024, 8 * 1024 * 1024)

/** For what the computer has not heard of. For everything else it keeps the time itself. */
private const val KEPT_FOR = 7 * 24 * 60 * 60 * 1000L
private const val MAX_RECORDS = 500
private const val MAX_TEXT = 4L * 1024 * 1024
private const val SAVE_AFTER = 1500L

/** Drawing the progress more often would only cost battery. */
private const val SHOW_EVERY = 250L
private val MOVE_AGAIN_AFTER = listOf(1000L, 2000L, 5000L, 15_000L, 30_000L)
private const val TRANSFERS = "transfers"

/** Text and files between this device and one computer. Nothing in here reaches an agent. */
public class Transfers internal constructor(
    private val store: Store,
    private val files: FileStore,
    private val tools: ConnectionTools,
    /** Two of them, so that a large file one way does not hold up the other. */
    uploads: FileMover,
    downloads: FileMover,
    private val request: (RemoteOperation, (Reply) -> Unit) -> Unit,
    private val onChange: () -> Unit,
) {
    /** One direction. */
    private class Lane(val mover: FileMover) {
        /** What is moved, or being checked. */
        var item: String? = null
        var failures = 0
        var retry: Cancellable? = null
        var shownAt = 0L
    }

    private val mutableState = MutableStateFlow(TransfersState())
    private val upload = Lane(uploads)
    private val download = Lane(downloads)

    /** The computer's address while it is there and can do this. */
    private var address: String? = null

    /** Items with a request on its way. */
    private val asking = HashSet<String>()

    /** The computer has as many unfinished ones as it takes. */
    private var isFull = false
    private var saveTimer: Cancellable? = null
    private var isDestroyed = false
    private var lastReceipt = 0L

    public val state: StateFlow<TransfersState> = mutableState.asStateFlow()

    private val records get() = state.value.records
    private val limits get() = state.value.limits ?: USUAL_LIMITS

    private fun preview(item: TransferItem): String? =
        if (!item.isIncoming && (!item.state.isOver || item.state == TransferState.Done) && item.content is TransferContent.File) files.sentPreview(item.id) else null

    internal fun restore() {
        val saved = store.readJson(TRANSFERS).list().map(::decodeRecord).map { record ->
            // The app ended while it was copying, and what it copied from may be out of reach by now.
            if (record.isPreparing) record.copy(isPreparing = false, item = record.item.failed(TransferLoss.Other))
            else record.copy(sentPreview = preview(record.item))
        }
        lastReceipt = saved.filter { it.isReceived }.maxOfOrNull { it.receivedOrder } ?: 0
        update { it.copy(records = saved.sortedWith(transferOrder)) }
        expire()
        files.keepOnly(
            records.filter { !it.state.isOver }.mapTo(HashSet()) { it.id },
            records.filter { it.sentPreview != null }.mapTo(HashSet()) { it.id },
        )
    }

    /** The last read record may already have been trimmed. */
    internal fun restoreSeen(seen: Long?): Long {
        val cursor = seen ?: state.value.received.filter { it.receipt == null }.maxOfOrNull { it.receivedOrder } ?: 0
        lastReceipt = maxOf(lastReceipt, cursor)
        return cursor
    }

    internal fun online(address: String, limits: TransferLimits?) {
        this.address = address.takeIf { limits != null }
        update { it.copy(limits = limits, isTransferDisabled = limits == null) }
        asking.clear()
        isFull = false
        for (lane in listOf(upload, download)) {
            lane.retry?.cancel()
            lane.retry = null
            lane.failures = 0
        }
        if (limits == null) return
        expire()
        catchUp()
    }

    /** What is being moved has a connection of its own, and may go on. */
    internal fun offline() {
        address = null
        asking.clear()
        if (state.value.isTransferDisabled) update { it.copy(isTransferDisabled = false) }
    }

    internal fun received(items: List<TransferItem>) {
        items.forEach { merge(it) }
        trim()
        saveSoon()
        work()
    }

    internal fun stop() {
        for (lane in listOf(upload, download)) {
            lane.retry?.cancel()
            lane.mover.close()
        }
        saveNow()
    }

    internal fun destroy() {
        isDestroyed = true
        stop()
        saveTimer?.cancel()
        update { TransfersState() }
        files.destroy()
    }

    // --- What the user does

    /** Text that is too long goes as a file with this name. */
    public fun sendText(text: String, fileName: String, replyTo: String? = null) {
        if (isDestroyed || text.isBlank()) return
        if (text.toByteArray().size > limits.text) return sendFile(fileName, files.sourceOf(text), null)
        add(TransferRecord(outgoing(TransferContent.Text(text)).copy(replyTo = replyTo), isKnown = false))
        saveNow()
        work()
    }

    /** [size] is null when nobody knows before it is read. */
    public fun sendFile(name: String, source: FileSource, size: Long?, asFile: Boolean = false) {
        if (isDestroyed) return
        val item = outgoing(TransferContent.File(safeFileName(name), size ?: 0, "")).copy(asFile = asFile)
        val most = limits.bytes
        if (size != null && size > most) {
            add(TransferRecord(item.failed(TransferLoss.TooLarge), isKnown = false))
            return saveNow()
        }
        add(TransferRecord(item, isKnown = false, isPreparing = true))
        saveNow()
        files.take(item.id, source, most, if (asFile) "" else name) { taken ->
            // Cancelled meanwhile.
            if (find(item.id)?.isPreparing != true) return@take files.drop(item.id)
            when (taken) {
                is Taken.Ready -> change(item.id) {
                    val content = TransferContent.File(safeFileName(name), taken.size, taken.sha256)
                    it.copy(isPreparing = false, item = it.item.copy(content = content), sentPreview = files.sentPreview(item.id))
                }
                is Taken.Lost -> settle(item.id, item.failed(taken.loss))
            }
            saveNow()
            work()
        }
    }

    public fun cancel(id: String) {
        val record = find(id) ?: return
        if (record.state.isOver) return
        settle(id, record.item.copy(state = TransferState.Cancelled, until = null))
        saveNow()
        if (record.isKnown) tell(id, RemoteOperation.TransferCancel(id))
        work()
    }

    private fun outgoing(content: TransferContent): TransferItem {
        val now = tools.now()
        return TransferItem(tools.createId(), TransferPlace.Me, TransferPlace.Computer, now, content, TransferState.Waiting, until = now + KEPT_FOR)
    }

    // --- In step with the computer

    /** What ended while this device was away does not come by itself. */
    private fun catchUp() {
        val open = records.filter { it.isKnown && !it.item.state.isOver }.mapTo(HashSet()) { it.id }
        fun ask(before: String?) {
            request(RemoteOperation.TransferList(before = before)) { reply ->
                when (reply) {
                    is Reply.Success -> {
                        val page = decodeTransferPage(reply.data)
                        if (page.items.any { it.seq == null }) return@request work()
                        page.items.forEach { open -= it.id }
                        // Still being merged when the next page is asked for: that may be answered at once.
                        page.items.forEach { merge(it) }
                        if (open.isNotEmpty() && page.more && page.items.isNotEmpty()) return@request ask(page.items.last().id)
                        open.forEach(::forgotten)
                        trim()
                        saveNow()
                        work()
                    }
                    is Reply.Failure, Reply.TooLong -> work()
                    Reply.Lost -> Unit
                }
            }
        }
        ask(null)
    }

    /** The computer lost its list, or tidied it up. */
    private fun forgotten(id: String) {
        val record = find(id) ?: return
        if (record.item.state.isOver) return
        when {
            !record.item.isIncoming -> change(id) { it.copy(isKnown = false) }
            record.place != null -> settle(id, record.item.copy(state = TransferState.Done, until = null))
            else -> settle(id, record.item.copy(state = TransferState.Cancelled, until = null))
        }
    }

    private fun merge(item: TransferItem) {
        if (item.seq == null) return
        val known = find(item.id) ?: return add(TransferRecord(item))
        if (known.item.state.isOver && !known.isKnown) {
            change(item.id) { it.copy(item = it.item.copy(at = item.at, seq = item.seq), isKnown = true) }
        }
        if (known.item.state == TransferState.Done) {
            // A replay may predate the receipt. Never cancel a completed delivery or settle it twice.
            if (item.state == TransferState.Waiting && known.item.isIncoming && known.place != null) {
                tell(item.id, RemoteOperation.TransferFinish(item.id))
            }
            return
        }
        if (known.item.state.isOver) {
            // This device gave up on it while nobody could hear, or too late.
            if (!item.state.isOver) tellAgain(known) else if (item.state == TransferState.Done) settle(item.id, item)
        } else if (item.state.isOver) {
            settle(item.id, item, fromComputer = true)
        } else {
            change(item.id) { it.copy(item = item.copy(have = maxOf(item.have, it.item.have)), isKnown = true) }
        }
    }

    private fun tellAgain(record: TransferRecord) {
        val loss = record.item.loss
        val isRefused = record.item.isIncoming && loss != null
        tell(record.id, if (isRefused) RemoteOperation.TransferFinish(record.id, loss) else RemoteOperation.TransferCancel(record.id))
    }

    private fun tell(id: String, operation: RemoteOperation) {
        if (address == null || !asking.add(id)) return
        request(operation) { reply ->
            // Otherwise the next connection has cleared it.
            if (reply is Reply.Lost) return@request
            asking -= id
            // One that is only now being put in place cannot be called off. The computer says so when it is done.
            val item = decodeAnswer(reply)
            if (item != null && (item.id != id || item.seq == null)) return@request
            if (item != null && item.state.isOver) merge(item)
            // Whatever it said, asking the same again would not help.
            forgotten(id)
            saveSoon()
            work()
        }
    }

    /** Starts whatever can go on now. */
    private fun work() {
        if (address == null || isDestroyed) return
        for (record in records) {
            if (record.item.state.isOver || record.item.state == TransferState.Unknown || record.isPreparing || record.id in asking) continue
            if (record.item.isIncoming) take(record) else if (!record.isKnown && !isFull) offer(record)
        }
        startUpload()
        startDownload()
    }

    private fun decodeAnswer(reply: Reply): TransferItem? = (reply as? Reply.Success)?.let { decodeTransferred(it.data) }

    private fun offer(record: TransferRecord) {
        val id = record.id
        val operation = when (val content = record.item.content) {
            is TransferContent.Text -> RemoteOperation.TransferText(id, record.item.to, content.text, record.item.replyTo)
            is TransferContent.File -> RemoteOperation.TransferOffer(id, record.item.to, content.name, content.size, content.sha256, record.item.asFile)
            TransferContent.Unknown -> return
        }
        asking += id
        request(operation) { reply ->
            if (reply is Reply.Lost) return@request
            asking -= id
            when {
                reply is Reply.Success -> {
                    val item = decodeTransferred(reply.data)
                    if (item.id == id && item.seq != null) merge(item) else settle(id, record.item.failed(TransferLoss.Other))
                }
                reply is Reply.Failure && reply.error.code == ErrorCode.NotPossible -> isFull = true
                else -> settle(id, record.item.failed(TransferLoss.Other))
            }
            saveNow()
            work()
        }
    }

    private fun take(record: TransferRecord) {
        if (record.item.content is TransferContent.Text && record.place == null) {
            change(record.id) { it.copy(place = "") }
            // The computer deletes nothing, but it stops sending once it knows.
            saveNow()
        }
        if (find(record.id)?.place != null) tell(record.id, RemoteOperation.TransferFinish(record.id))
    }

    // --- Moving files

    private fun next(isIncoming: Boolean): Pair<TransferItem, TransferContent.File>? {
        for (record in records) {
            val content = record.item.content as? TransferContent.File ?: continue
            val canMove = record.item.state == TransferState.Waiting || record.item.state == TransferState.Moving
            if (canMove && record.isKnown && record.place == null && record.item.isIncoming == isIncoming) return record.item to content
        }
        return null
    }

    private fun startUpload() {
        val address = address ?: return
        if (upload.item != null || upload.retry != null) return
        val (item, content) = next(isIncoming = false) ?: return
        val reader = files.reader(item.id) ?: return lose(item, TransferLoss.Changed)
        begin(upload, item.id)
        upload.mover.send(address, item.id, content.size, limits.window, reader, { progress(upload, item.id, it) }) { end ->
            upload.item = null
            when (end) {
                is MoveEnd.Settled -> received(listOf(end.item))
                MoveEnd.DeviceFailed -> lose(item, TransferLoss.Changed)
                else -> goOnLater(upload, item.id, end)
            }
            showMoving()
        }
    }

    private fun startDownload() {
        val address = address ?: return
        if (download.item != null || download.retry != null) return
        val (item, content) = next(isIncoming = true) ?: return
        val id = item.id
        if (files.have(id) > content.size) files.drop(id)
        val at = files.have(id)
        if (!files.hasSpace(id, content.size)) return lose(item, TransferLoss.NoSpace)
        val writer = files.writer(id) ?: return lose(item, TransferLoss.Unwritable)
        begin(download, id)
        if (isPreviewPhoto(content.name)) change(id) { it.copy(part = files.incomingPath(id)) }
        if (at == content.size) {
            writer.close()
            return check(id, content)
        }
        download.mover.receive(address, id, content.size, at, writer, { progress(download, id, it) }) { end ->
            when (end) {
                MoveEnd.Received -> return@receive check(id, content)
                is MoveEnd.Settled -> {
                    download.item = null
                    received(listOf(end.item))
                }
                MoveEnd.DeviceFailed -> {
                    download.item = null
                    lose(item, if (files.hasSpace(id, content.size)) TransferLoss.Unwritable else TransferLoss.NoSpace)
                }
                else -> {
                    download.item = null
                    goOnLater(download, id, end)
                }
            }
            showMoving()
        }
    }

    /** The lane stays taken meanwhile, so that it is not fetched again. */
    private fun check(id: String, content: TransferContent.File) {
        files.keep(id, safeFileName(content.name), content.sha256) { kept ->
            if (download.item == id) download.item = null
            val record = find(id)
            // After a cancel the file stays: it is complete, and the user sees it was cancelled too late.
            if (isDestroyed || record == null) return@keep
            when (kept) {
                is Kept.At -> {
                    val item = record.item.copy(state = if (record.item.state.isOver) TransferState.Done else record.item.state, have = content.size)
                    change(id) { it.copy(place = kept.place, item = item, part = null) }
                }
                is Kept.Lost -> if (!record.item.state.isOver) lose(record.item, kept.loss)
            }
            showMoving()
            saveNow()
            work()
        }
    }

    private fun begin(lane: Lane, id: String) {
        lane.item = id
        lane.shownAt = 0
        showMoving()
    }

    private fun progress(lane: Lane, id: String, have: Long) {
        lane.failures = 0
        val now = tools.uptime()
        val record = find(id) ?: return
        val size = (record.item.content as? TransferContent.File)?.size
        val firstPreview = record.part != null && record.item.have < PREVIEW_START && have >= PREVIEW_START
        if (!firstPreview && lane.shownAt != 0L && now - lane.shownAt < SHOW_EVERY && have != size) return
        lane.shownAt = maxOf(now, 1)
        change(id) { it.copy(item = it.item.copy(state = TransferState.Moving, have = have)) }
        saveSoon()
    }

    private fun goOnLater(lane: Lane, id: String, end: MoveEnd) {
        if (find(id)?.item?.state == TransferState.Moving) change(id) {
            val have = if (lane === download) files.have(id) else it.item.have
            it.copy(item = it.item.copy(state = TransferState.Waiting, have = have))
        }
        // The next connection goes on at once.
        if (address == null) return
        val delay = MOVE_AGAIN_AFTER[minOf(lane.failures, MOVE_AGAIN_AFTER.size - 1)]
        lane.failures += 1
        lane.retry = tools.after(delay) {
            lane.retry = null
            // It may have ended on the computer, or not be known there any more.
            if (end == MoveEnd.Refused) catchUp() else work()
        }
    }

    /** This device cannot send it, or not take it. */
    private fun lose(item: TransferItem, loss: TransferLoss) {
        settle(item.id, item.failed(loss))
        saveNow()
        find(item.id)?.let(::tellAgain)
        work()
    }

    // --- The list

    private fun find(id: String): TransferRecord? = records.find { it.id == id }

    private fun add(record: TransferRecord) {
        val index = records.indexOfLast { transferOrder.compare(it, record) <= 0 } + 1
        val added = if (record.isReceived) record.copy(receipt = ++lastReceipt) else record
        update { it.copy(records = it.records.take(index) + added + it.records.drop(index)) }
    }

    private fun change(id: String, change: (TransferRecord) -> TransferRecord) {
        val index = records.indexOfFirst { it.id == id }
        if (index < 0) return
        val previous = records[index]
        var next = change(previous)
        if (!previous.isReceived && next.isReceived && next.receipt == null) next = next.copy(receipt = ++lastReceipt)
        // An older response can arrive after the event that supplied the sequence.
        if (previous.item.seq != null && previous.item.seq != next.item.seq) {
            next = next.copy(item = next.item.copy(seq = previous.item.seq))
        }
        val changed = records.toMutableList()
        changed[index] = next
        if (transferOrder.compare(previous, next) != 0) changed.sortWith(transferOrder)
        update { it.copy(records = changed) }
    }

    /** Ends it here, with what belongs to it. */
    private fun settle(id: String, item: TransferItem, fromComputer: Boolean = false) {
        val thumbnail = preview(item)
        change(id) { it.copy(item = item, isKnown = it.isKnown || fromComputer, isPreparing = false, sentPreview = thumbnail, part = null) }
        isFull = false
        // What is being checked is let finish: it is not a part any more.
        for (lane in listOf(upload, download)) {
            if (lane.item != id || !lane.mover.isMoving) continue
            lane.item = null
            lane.mover.cancel()
        }
        if (download.item != id) files.drop(id, keepPreview = thumbnail != null)
        showMoving()
    }

    private fun showMoving() {
        val isMoving = upload.item != null || download.item != null
        if (state.value.isMoving != isMoving) update { it.copy(isMoving = isMoving) }
    }

    private fun expire() {
        val now = tools.now()
        for (record in records) {
            if (record.isKnown || record.item.state.isOver || now - record.item.at < KEPT_FOR) continue
            settle(record.id, record.item.copy(state = TransferState.Expired, until = null))
        }
    }

    private fun trim() {
        var count = records.size
        var text = records.sumOf { textSize(it) }
        if (count <= MAX_RECORDS && text <= MAX_TEXT) return
        val kept = records.filter { record ->
            val isExtra = (count > MAX_RECORDS || text > MAX_TEXT) && record.item.state.isOver
            if (isExtra) {
                count -= 1
                if (record.sentPreview != null) files.drop(record.id)
                text -= textSize(record)
            }
            !isExtra
        }
        update { it.copy(records = kept) }
    }

    private fun textSize(record: TransferRecord): Long = (record.item.content as? TransferContent.Text)?.text?.length?.toLong() ?: 0

    private fun update(change: (TransfersState) -> TransfersState) {
        val before = mutableState.value
        mutableState.value = change(before)
        val after = mutableState.value
        if (before.isMoving != after.isMoving || before.received.size != after.received.size) onChange()
    }

    internal fun saveNow() {
        saveTimer?.cancel()
        saveTimer = null
        if (!isDestroyed) store.writeJson(TRANSFERS, JsonArray(records.map(::encodeRecord)))
    }

    private fun saveSoon() {
        if (saveTimer == null) saveTimer = tools.after(SAVE_AFTER) { saveNow() }
    }
}

private fun TransferItem.failed(loss: TransferLoss) = copy(state = TransferState.Failed, loss = loss, until = null)

private fun encodeRecord(record: TransferRecord): JsonElement {
    val item = record.item
    val file = item.content as? TransferContent.File
    return record(
        "item" to record(
            "item" to text(item.id),
            "from" to encodePlace(item.from),
            "to" to encodePlace(item.to),
            "at" to JsonPrimitive(item.at),
            "replyTo" to text(item.replyTo),
            "asFile" to if (item.asFile) JsonPrimitive(true) else null,
            "seq" to item.seq?.let(::JsonPrimitive),
            "text" to text((item.content as? TransferContent.Text)?.text),
            "name" to text(file?.name),
            "size" to file?.let { JsonPrimitive(it.size) },
            "sha256" to text(file?.sha256),
            "have" to JsonPrimitive(item.have),
            // Nothing is on its way while the app does not run.
            "state" to text((if (item.state == TransferState.Moving) TransferState.Waiting else item.state).wire),
            "why" to text(item.loss?.wire),
            "until" to item.until?.let(::JsonPrimitive),
        ),
        "known" to JsonPrimitive(record.isKnown),
        "preparing" to JsonPrimitive(record.isPreparing),
        "place" to text(record.place),
        "receipt" to record.receipt?.let(::JsonPrimitive),
    )
}

private fun encodePlace(place: TransferPlace): JsonElement = when (place) {
    TransferPlace.Me -> record("kind" to text("me"))
    TransferPlace.Computer -> record("kind" to text("computer"))
    is TransferPlace.Device -> record("kind" to text("device"), "device" to text(place.id), "name" to text(place.name))
}

private fun decodeRecord(value: JsonElement): TransferRecord {
    val saved = value.fields()
    return TransferRecord(
        decodeTransferItem(saved["item"]), saved["known"].flag(), saved["preparing"].flag(), saved["place"].textOrNull(),
        receipt = saved["receipt"].numberOrNull(),
    )
}
