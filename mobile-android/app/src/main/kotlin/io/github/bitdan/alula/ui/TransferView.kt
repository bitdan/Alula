package io.github.bitdan.alula.ui

import androidx.compose.runtime.produceState
import io.github.bitdan.alula.platform.thumbnail
import io.github.bitdan.alula.sync.partialPhoto
import android.content.res.Resources
import android.net.Uri
import androidx.compose.foundation.Image
import androidx.compose.ui.graphics.asImageBitmap
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts.OpenMultipleDocuments
import androidx.activity.result.contract.ActivityResultContracts.PickMultipleVisualMedia
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.clearText
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.platform.SharedContent
import io.github.bitdan.alula.platform.describeFile
import io.github.bitdan.alula.protocol.TransferContent
import io.github.bitdan.alula.protocol.TransferLoss
import io.github.bitdan.alula.protocol.TransferState
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.TransferRecord
import io.github.bitdan.alula.sync.Transfers
import io.github.bitdan.alula.sync.composeMessage
import io.github.bitdan.alula.sync.safeFileName
import io.github.bitdan.alula.sync.transferClock
import io.github.bitdan.alula.sync.transferDivider
import java.time.ZoneId
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// Text and files between this device and a computer.

/** The chat with a computer. [onShowList] is null when the list is next to it. */
@Composable
fun ComputerPane(paired: PairedComputer, onShowList: (() -> Unit)?, onSeen: () -> Unit) {
    val input = rememberTextFieldState()
    var reply by remember(paired) { mutableStateOf<Pair<String, String>?>(null) }
    val quote: (String, String) -> Unit = { id, words ->
        val excerpt = composeMessage(listOf(words), "")
        reply = id to excerpt
        input.setTextAndPlaceCursorAtEnd(composeMessage(listOf(words), input.text.toString()) + if (input.text.isBlank()) "\n\n" else "")
    }
    val name by paired.computer.state.watch { it.name.ifEmpty { paired.addresses.first() } }
    val isOnline by paired.computer.state.watch { it.status == LinkStatus.Online }
    val received by paired.computer.transfers.state.watch { it.received.maxOfOrNull { record -> record.receivedOrder } }
    val zone = rememberTransferZone()
    val lifecycle = LocalLifecycleOwner.current
    LaunchedEffect(lifecycle, received) { lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { onSeen() } }
    Column {
        Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 6.dp), verticalAlignment = Alignment.CenterVertically) {
            Box(Modifier.size(48.dp)) {
                if (onShowList != null) SymbolButton(R.drawable.ic_back, stringResource(R.string.back), onClick = onShowList)
            }
            Column(Modifier.weight(1f).padding(horizontal = 4.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(name, Modifier.semantics { heading() }, fontSize = 16.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold, maxLines = 1, overflow = TextOverflow.Ellipsis)
                Text(stringResource(if (isOnline) R.string.status_online else R.string.device_offline), color = palette.muted, fontSize = 12.sp, lineHeight = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
            DeviceMedia(paired.computer.transfers, zone, quote)
        }
        HorizontalDivider(color = palette.border)
        TransferNotice(paired.computer)
        RecordList(paired.computer.transfers, Modifier.weight(1f), zone, received ?: 0L, quote)
        TransferComposer(paired.computer.transfers, input, reply) { reply = null }
    }
}

/** Why nothing is on its way now. */
@Composable
private fun TransferNotice(computer: Computer) {
    val status by computer.state.watch { it.status }
    val isTransferDisabled by computer.transfers.state.watch { it.isTransferDisabled }
    val text = when (status) {
        LinkStatus.Online -> if (isTransferDisabled) R.string.transfer_disabled else return
        LinkStatus.Connecting, LinkStatus.Reconnecting -> describe(status)
        else -> R.string.transfer_offline
    }
    Column(Modifier.fillMaxWidth().background(palette.card)) {
        Small(stringResource(text), Modifier.padding(horizontal = 16.dp, vertical = 10.dp))
        HorizontalDivider(color = palette.border)
    }
}

@Composable
private fun RecordList(transfers: Transfers, modifier: Modifier, zone: ZoneId, latestReceived: Long, quote: (String, String) -> Unit) {
    val records by transfers.state.watch { state -> state.records.asReversed() }
    val list = rememberLazyListState()
    Box(modifier.fillMaxWidth()) {
        LazyColumn(
            Modifier.fillMaxSize(), list, PaddingValues(start = 16.dp, end = 16.dp, top = 16.dp, bottom = 7.dp),
            reverseLayout = true, verticalArrangement = Arrangement.Bottom,
        ) {
            // Keep a stable first item at the bottom. Elsewhere the visible record's key anchors the list.
            item(key = "end") { Spacer(Modifier.size(1.dp)) }
            itemsIndexed(records, { _, record -> record.id }) { index, record ->
                val previous = records.getOrNull(index + 1)?.item
                val date = transferDivider(record.item.at, previous?.at, zone)
                val grouped = date == null && previous != null && previous.isIncoming == record.item.isIncoming &&
                    previous.at > 0 && record.item.at >= previous.at && record.item.at - previous.at <= 120_000L
                Column(Modifier.padding(top = if (grouped) 3.dp else 8.dp)) {
                    if (date != null) {
                        Text(date, Modifier.align(Alignment.CenterHorizontally).padding(vertical = 8.dp), color = palette.muted, fontSize = 12.sp)
                    }
                    RecordRow(record, transfers, quote, zone)
                }
            }
            item(key = "about") {
                val folder = stringResource(R.string.transfer_folder)
                Hint(if (records.isEmpty()) stringResource(R.string.transfer_empty) + "\n" + folder else folder, Modifier.fillMaxWidth().padding(vertical = 8.dp))
            }
        }
        if (list.canScrollBackward) {
            val seen = remember(transfers) { latestReceived }
            val unread = latestReceived > seen
            Pill(Modifier.align(Alignment.BottomCenter), unread, onClick = { list.requestScrollToItem(0) }) {
                Icon(painterResource(R.drawable.ic_latest), null, Modifier.size(16.dp))
                if (unread) Text(stringResource(R.string.unread), color = palette.accent, fontSize = 14.sp)
                Text(stringResource(R.string.latest), fontSize = 14.sp)
            }
        }
    }
}

@Composable
fun RecordRow(record: TransferRecord, transfers: Transfers, quote: (String, String) -> Unit, zone: ZoneId) {
    val clock = transferClock(record.item.at, zone)
    val forward = LocalForward.current
    var open by remember { mutableStateOf(false) }
    var selecting by remember { mutableStateOf(false) }
    val close = { open = false }
    val logic = LocalLogic.current
    val copy = rememberCopy()
    var hasCopied by remember { mutableStateOf(false) }
    LaunchedEffect(hasCopied) {
        delay(2000)
        hasCopied = false
    }
    val isIncoming = record.item.isIncoming
    BoxWithConstraints(Modifier.fillMaxWidth(), if (isIncoming) Alignment.CenterStart else Alignment.CenterEnd) {
        val bubble = Modifier.widthIn(max = maxWidth * 0.88f)
            .clip(RoundedCornerShape(16.dp)).background(if (isIncoming) palette.card else palette.bubble)
        Column(bubble.padding(horizontal = 12.dp, vertical = 7.dp), Arrangement.spacedBy(3.dp)) {
            when (val content = record.item.content) {
                is TransferContent.Text -> Column {
                    Text(
                        transferText(content.text),
                        Modifier.combinedClickable(
                            onClickLabel = stringResource(R.string.copy),
                            role = Role.Button,
                            onLongClick = { open = true },
                            onClick = { copy(content.text); hasCopied = true },
                        ),
                        fontSize = 16.sp,
                        lineHeight = 23.sp,
                    )
                    LinkCard(content.text)
                    DropdownMenu(open, close, containerColor = palette.surface) {
                        MenuItem(R.string.quote, onClose = close) { quote(record.id, content.text) }
                        MenuItem(R.string.copy, onClose = close) { copy(content.text) }
                        MenuItem(R.string.select_text, onClose = close) { selecting = true }
                        MenuItem(R.string.forward, onClose = close) { forward(Forward(content.text)) }
                        if (!record.state.isOver && record.state != TransferState.Unknown) {
                            MenuItem(R.string.cancel, onClose = close) { logic.post { transfers.cancel(record.id) } }
                        }
                    }
                    if (selecting) WholeText(content.text, stringResource(R.string.select_text)) { selecting = false }
                }
                is TransferContent.File -> FileActions(record, transfers, quote) { FileBubble(record, content, it) }
                TransferContent.Unknown -> Text(stringResource(R.string.transfer_unknown), color = palette.muted, fontSize = 15.sp)
            }
            Row(Modifier.align(Alignment.End), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
                val resources = LocalResources.current
                val isLost = record.state == TransferState.Failed || record.state == TransferState.Expired
                val state = describe(record, resources)
                val label = when {
                    hasCopied -> "$clock · ${resources.getString(R.string.copied)}"
                    record.state == TransferState.Done -> if (isIncoming) clock else "$clock ✓✓"
                    record.state == TransferState.Waiting && !record.isPreparing && record.item.have == 0L -> "$clock ◷"
                    else -> "$clock · $state"
                }
                Text(
                    label,
                    Modifier.weight(1f, fill = false).semantics { contentDescription = "$clock · $state" },
                    color = if (isLost) palette.danger else palette.muted,
                    fontSize = 12.sp,
                    lineHeight = 16.sp,
                )
                if (!record.state.isOver && record.state != TransferState.Unknown) PlainButton(stringResource(R.string.cancel)) { logic.post { transfers.cancel(record.id) } }
            }
        }
    }
}

@Composable
private fun FileBubble(record: TransferRecord, file: TransferContent.File, modifier: Modifier) {
    val active = file.size > 0 && (record.state == TransferState.Moving ||
        (record.state == TransferState.Waiting && !record.isPreparing && record.item.have > 0))
    val have = record.item.have.coerceIn(0, file.size.coerceAtLeast(0))
    val part = record.partialPhoto
    val image = if (part == null) transferThumbnail(record) else androidx.compose.runtime.key(record.id, part.path) {
        produceState<android.graphics.Bitmap?>(null, part.count) {
            part.thumbnail()?.let { value = it }
        }.value
    }
    if (image != null && record.state == TransferState.Done) {
        Column(modifier, Arrangement.spacedBy(4.dp)) {
            Image(image.asImageBitmap(), safeFileName(file.name), Modifier.size(240.dp, 180.dp).clip(RoundedCornerShape(12.dp)))
            if (record.videoUri != null) Text("▶ " + safeFileName(file.name), maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(transferSize(file.size), Modifier.padding(horizontal = 6.dp), color = palette.muted, fontSize = 13.sp)
        }
        return
    }
    Column(modifier, Arrangement.spacedBy(8.dp)) {
        if (image != null) {
            Image(image.asImageBitmap(), safeFileName(file.name), Modifier.size(240.dp, 180.dp).clip(RoundedCornerShape(12.dp)))
        }
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(painterResource(R.drawable.ic_file), null, Modifier.size(22.dp), palette.muted)
            Column(Modifier.weight(1f, fill = false)) {
                // As it is on this device.
                Text(safeFileName(file.name), fontSize = 16.sp, lineHeight = 22.sp, maxLines = 2, overflow = TextOverflow.MiddleEllipsis)
                // Nobody knows it yet while the file is still being copied.
                if (!record.isPreparing || file.size > 0) {
                    val bytes = if (active) transferSize(have) + " / " + transferSize(file.size) else transferSize(file.size)
                    Text(bytes, color = palette.muted, fontSize = 13.sp)
                }
            }
        }
        if (active) {
            val label = describe(record, LocalResources.current)
            LinearProgressIndicator(
                progress = { have.toFloat() / file.size },
                Modifier.fillMaxWidth().semantics { contentDescription = label },
                trackColor = palette.border,
            )
        }
    }
}

@Composable
private fun TransferComposer(transfers: Transfers, input: TextFieldState, reply: Pair<String, String>?, onSent: () -> Unit) {
    val logic = LocalLogic.current
    val textName = stringResource(R.string.transfer_text_name)
    val canSend = input.text.isNotBlank()
    val shape = RoundedCornerShape(26.dp)
    Row(
        Modifier.padding(horizontal = 12.dp, vertical = 8.dp).background(palette.surface, shape).border(1.dp, palette.border, shape).padding(5.dp),
        Arrangement.spacedBy(6.dp),
        Alignment.CenterVertically,
    ) {
        AddFiles(transfers)
        PlainField(
            input,
            stringResource(R.string.transfer_hint),
            Modifier.weight(1f).heightIn(min = 40.dp, max = 180.dp).padding(horizontal = 8.dp, vertical = 9.dp),
            stringResource(R.string.transfer_hint),
            TextFieldLineLimits.MultiLine(),
            KeyboardOptions(KeyboardCapitalization.Sentences),
        )
        SymbolButton(R.drawable.ic_send, stringResource(R.string.send), isFilled = true, enabled = canSend) {
            val text = input.text.toString()
            input.clearText()
            val replyTo = reply?.takeIf { text.startsWith(it.second) }?.first
            onSent()
            logic.post { transfers.sendText(text, textFileName(textName), replyTo) }
        }
    }
}

/** For text that is too long to be sent as such. */
internal fun textFileName(name: String) = "$name-${System.currentTimeMillis()}.txt"

@Composable
private fun AddFiles(transfers: Transfers) {
    val files = rememberSendFiles(asFile = true)
    val send = rememberSendFiles()
    var isOpen by remember { mutableStateOf(false) }
    val close = { isOpen = false }
    var isPasting by remember(transfers) { mutableStateOf(false) }
    if (isPasting) PasteImage(transfers) { isPasting = false }
    val pickFiles = rememberLauncherForActivityResult(OpenMultipleDocuments()) { files(transfers, it) }
    val pickPhotos = rememberLauncherForActivityResult(PickMultipleVisualMedia()) { send(transfers, it) }
    Box {
        SymbolButton(R.drawable.ic_add, stringResource(R.string.transfer_add)) { isOpen = true }
        DropdownMenu(isOpen, close, containerColor = palette.surface) {
            MenuItem(R.string.transfer_paste_image, onClose = close) { isPasting = true }
            MenuItem(R.string.transfer_choose_files, onClose = close) { pickFiles.launch(arrayOf("*/*")) }
            MenuItem(R.string.transfer_choose_photos, onClose = close) { pickPhotos.launch(PickVisualMediaRequest(PickVisualMedia.ImageAndVideo)) }
        }
    }
}

/** Goes on when the page that began it is closed. */
@Composable
private fun rememberSendFiles(asFile: Boolean = false): (Transfers, List<Uri>) -> Unit {
    val logic = LocalLogic.current
    val scope = LocalAppScope.current
    val context = LocalContext.current.applicationContext
    return { transfers, files ->
        scope.launch {
            for (uri in files) {
                val file = describeFile(context, uri)
                logic.post { transfers.sendFile(file.name, file.source, file.size, asFile) }
            }
        }
    }
}

/** What another app shares, and where it may go. */
@Composable
fun ShareSheet(shared: SharedContent, computers: List<PairedComputer>, onClose: () -> Unit, onChosen: (PairedComputer) -> Unit) {
    val logic = LocalLogic.current
    val send = rememberSendFiles()
    val textName = stringResource(R.string.transfer_text_name)
    Sheet(stringResource(R.string.transfer_send_to), onClose) {
        SheetPage {
            val files = if (shared.files.isEmpty()) null else stringResource(R.string.transfer_files, shared.files.size)
            Hint(listOfNotNull(shared.text?.take(200), files).joinToString("\n"))
            if (computers.isEmpty()) Hint(stringResource(R.string.transfer_not_paired))
            if (computers.isNotEmpty()) {
                Group {
                    GroupRows(computers) { item ->
                        val name by item.computer.state.watch { it.name.ifEmpty { item.addresses.first() } }
                        val status by item.computer.state.watch { it.status }
                        GroupRow(name, note = stringResource(describe(status))) {
                            val transfers = item.computer.transfers
                            shared.text?.let { text -> logic.post { transfers.sendText(text, textFileName(textName)) } }
                            send(transfers, shared.files)
                            onClose()
                            onChosen(item)
                        }
                    }
                }
            }
        }
    }
}

fun describe(record: TransferRecord, resources: Resources): String {
    val item = record.item
    val size = (item.content as? TransferContent.File)?.size ?: 0
    val percent = transferPercent(item.have, size)
    return when (record.state) {
        TransferState.Waiting -> when {
            record.isPreparing -> resources.getString(R.string.transfer_preparing)
            item.have > 0 -> resources.getString(R.string.transfer_paused, percent)
            else -> resources.getString(R.string.transfer_waiting)
        }
        TransferState.Moving -> resources.getString(R.string.transfer_moving, percent)
        TransferState.Done -> resources.getString(if (item.isIncoming) R.string.transfer_received else R.string.transfer_sent)
        TransferState.Cancelled -> resources.getString(R.string.transfer_cancelled)
        TransferState.Expired -> resources.getString(R.string.transfer_expired)
        TransferState.Failed -> resources.getString(describe(item.loss ?: TransferLoss.Other, isHere = item.isIncoming || !record.isKnown, item.isIncoming))
        TransferState.Unknown -> resources.getString(R.string.transfer_unknown)
    }
}

/** [isHere]: this device is the one that ran into it. */
@StringRes
private fun describe(loss: TransferLoss, isHere: Boolean, isIncoming: Boolean): Int = when (loss) {
    TransferLoss.NoSpace -> if (isHere) R.string.transfer_no_space else R.string.transfer_no_space_there
    TransferLoss.NoFolder -> if (isHere) R.string.transfer_unwritable else R.string.transfer_no_folder_there
    TransferLoss.Unwritable -> if (isHere) R.string.transfer_unwritable else R.string.transfer_unwritable_there
    TransferLoss.TooLarge -> R.string.transfer_too_large
    TransferLoss.Changed -> if (isIncoming) R.string.transfer_changed_there else R.string.transfer_changed
    TransferLoss.Mismatch -> R.string.transfer_mismatch
    TransferLoss.Other -> R.string.transfer_other
}
