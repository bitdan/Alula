package io.github.bitdan.alula.ui

import android.content.res.Resources
import android.net.Uri
import android.text.format.Formatter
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
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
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
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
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
import io.github.bitdan.alula.platform.OpenResult
import io.github.bitdan.alula.platform.SharedContent
import io.github.bitdan.alula.platform.describeFile
import io.github.bitdan.alula.platform.openReceived
import io.github.bitdan.alula.platform.shareReceived
import io.github.bitdan.alula.protocol.TransferContent
import io.github.bitdan.alula.protocol.TransferLoss
import io.github.bitdan.alula.protocol.TransferState
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.TransferRecord
import io.github.bitdan.alula.sync.Transfers
import io.github.bitdan.alula.sync.composeMessage
import io.github.bitdan.alula.sync.safeFileName
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// Text and files between this device and a computer.

/** The chat with a computer. [onShowList] is null when the list is next to it. */
@Composable
fun ComputerPane(paired: PairedComputer, onShowList: (() -> Unit)?, onSeen: () -> Unit) {
    val input = rememberTextFieldState()
    val quote: (String) -> Unit = { input.setTextAndPlaceCursorAtEnd(composeMessage(listOf(it), input.text.toString()) + if (input.text.isBlank()) "\n\n" else "") }
    val name by paired.computer.state.watch { it.name.ifEmpty { paired.addresses.first() } }
    val isOnline by paired.computer.state.watch { it.status == LinkStatus.Online }
    val received by paired.computer.transfers.state.watch { it.received.size }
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
            DeviceMedia(paired.computer.transfers, quote)
        }
        HorizontalDivider(color = palette.border)
        TransferNotice(paired.computer)
        RecordList(paired.computer.transfers, Modifier.weight(1f), quote)
        TransferComposer(paired.computer.transfers, input)
    }
}

/** Why nothing is on its way now. */
@Composable
private fun TransferNotice(computer: Computer) {
    val status by computer.state.watch { it.status }
    val isTooOld by computer.transfers.state.watch { it.isTooOld }
    val text = when (status) {
        LinkStatus.Online -> if (isTooOld) R.string.transfer_too_old else return
        LinkStatus.Connecting, LinkStatus.Reconnecting -> describe(status)
        else -> R.string.transfer_offline
    }
    Column(Modifier.fillMaxWidth().background(palette.card)) {
        Small(stringResource(text), Modifier.padding(horizontal = 16.dp, vertical = 10.dp))
        HorizontalDivider(color = palette.border)
    }
}

@Composable
private fun RecordList(transfers: Transfers, modifier: Modifier, quote: (String) -> Unit) {
    val records by transfers.state.watch { state -> state.records.asReversed() }
    val now by produceState(System.currentTimeMillis()) {
        while (true) {
            delay(30_000)
            value = System.currentTimeMillis()
        }
    }
    val list = rememberLazyListState()
    val newest = records.firstOrNull()?.id
    LaunchedEffect(newest) { list.animateScrollToItem(0) }
    LazyColumn(modifier.fillMaxWidth(), list, PaddingValues(16.dp), reverseLayout = true, verticalArrangement = Arrangement.spacedBy(14.dp, Alignment.Bottom)) {
        items(records, { it.id }) { RecordRow(it, now, transfers, quote) }
        item(key = "about") {
            val folder = stringResource(R.string.transfer_folder)
            Hint(if (records.isEmpty()) stringResource(R.string.transfer_empty) + "\n" + folder else folder, Modifier.fillMaxWidth().padding(vertical = 8.dp))
        }
    }
}

@Composable
fun RecordRow(record: TransferRecord, now: Long, transfers: Transfers, quote: (String) -> Unit) {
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
        Column(Modifier.widthIn(max = maxWidth * 0.88f), Arrangement.spacedBy(4.dp), if (isIncoming) Alignment.Start else Alignment.End) {
            val bubble = Modifier.clip(RoundedCornerShape(16.dp)).background(if (isIncoming) palette.card else palette.bubble)
            when (val content = record.item.content) {
                is TransferContent.Text -> Box {
                    Text(
                        content.text,
                        bubble.combinedClickable(
                            onClickLabel = stringResource(R.string.copy),
                            role = Role.Button,
                            onLongClick = { open = true },
                            onClick = { copy(content.text); hasCopied = true },
                        ).padding(horizontal = 14.dp, vertical = 10.dp),
                        fontSize = 16.sp,
                        lineHeight = 23.sp,
                    )
                    DropdownMenu(open, close, containerColor = palette.surface) {
                        MenuItem(R.string.quote, onClose = close) { quote(content.text) }
                        MenuItem(R.string.copy, onClose = close) { copy(content.text) }
                        MenuItem(R.string.select_text, onClose = close) { selecting = true }
                        MenuItem(R.string.forward, onClose = close) { forward(Forward(content.text)) }
                        if (!record.state.isOver && record.state != TransferState.Unknown) {
                            MenuItem(R.string.cancel, onClose = close) { logic.post { transfers.cancel(record.id) } }
                        }
                    }
                    if (selecting) WholeText(content.text, stringResource(R.string.select_text)) { selecting = false }
                }
                is TransferContent.File -> FileActions(record, transfers, quote) { FileBubble(record, content, bubble.then(it)) }
                TransferContent.Unknown -> Text(stringResource(R.string.transfer_unknown), bubble.padding(horizontal = 14.dp, vertical = 10.dp), color = palette.muted, fontSize = 15.sp)
            }
            Row(Modifier.padding(horizontal = 6.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
                val resources = LocalResources.current
                val isLost = record.state == TransferState.Failed || record.state == TransferState.Expired
                val state = if (hasCopied) resources.getString(R.string.copied) else describe(record, resources)
                Text(
                    listOf(agoText(record.item.at, now, resources), state).filter { it.isNotEmpty() }.joinToString(" · "),
                    Modifier.weight(1f, fill = false),
                    color = if (isLost) palette.danger else palette.muted,
                    fontSize = 13.sp,
                    lineHeight = 18.sp,
                )
                if (!record.state.isOver && record.state != TransferState.Unknown) PlainButton(stringResource(R.string.cancel)) { logic.post { transfers.cancel(record.id) } }
            }
        }
    }
}

@Composable
private fun FileBubble(record: TransferRecord, file: TransferContent.File, modifier: Modifier) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val notice = rememberNotice()
    val place = record.availableFile
    val act = { action: suspend (String) -> OpenResult ->
        scope.launch {
            when (action(place.orEmpty())) {
                OpenResult.Opened -> Unit
                OpenResult.Missing -> notice(R.string.transfer_file_missing)
                OpenResult.NoApp -> notice(R.string.transfer_no_app)
            }
        }
        Unit
    }
    Column(modifier.padding(horizontal = 14.dp, vertical = 10.dp), Arrangement.spacedBy(8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(10.dp), verticalAlignment = Alignment.CenterVertically) {
            Icon(painterResource(R.drawable.ic_file), null, Modifier.size(22.dp), palette.muted)
            Column(Modifier.weight(1f, fill = false)) {
                // As it is on this device.
                Text(safeFileName(file.name), fontSize = 16.sp, lineHeight = 22.sp, maxLines = 2, overflow = TextOverflow.MiddleEllipsis)
                // Nobody knows it yet while the file is still being copied.
                if (!record.isPreparing || file.size > 0) Text(Formatter.formatFileSize(context, file.size), color = palette.muted, fontSize = 13.sp)
            }
        }
        if (record.state == TransferState.Moving && file.size > 0) {
            val label = describe(record, LocalResources.current)
            LinearProgressIndicator(
                progress = { record.item.have.toFloat() / file.size },
                Modifier.fillMaxWidth().semantics { contentDescription = label },
                trackColor = palette.border,
            )
        }
        if (place != null) {
            Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                SideButton(stringResource(R.string.transfer_open)) { act { openReceived(context, it, safeFileName(file.name)) } }
                SideButton(stringResource(R.string.transfer_share)) { act { shareReceived(context, it, safeFileName(file.name)) } }
            }
        }
    }
}

@Composable
private fun TransferComposer(transfers: Transfers, input: TextFieldState) {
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
            logic.post { transfers.sendText(text, textFileName(textName)) }
        }
    }
}

/** For text that is too long to be sent as such. */
internal fun textFileName(name: String) = "$name-${System.currentTimeMillis()}.txt"

@Composable
private fun AddFiles(transfers: Transfers) {
    val send = rememberSendFiles()
    var isOpen by remember { mutableStateOf(false) }
    val close = { isOpen = false }
    val pickFiles = rememberLauncherForActivityResult(OpenMultipleDocuments()) { send(transfers, it) }
    val pickPhotos = rememberLauncherForActivityResult(PickMultipleVisualMedia()) { send(transfers, it) }
    Box {
        SymbolButton(R.drawable.ic_add, stringResource(R.string.transfer_add)) { isOpen = true }
        DropdownMenu(isOpen, close, containerColor = palette.surface) {
            MenuItem(R.string.transfer_choose_files, onClose = close) { pickFiles.launch(arrayOf("*/*")) }
            MenuItem(R.string.transfer_choose_photos, onClose = close) { pickPhotos.launch(PickVisualMediaRequest(PickVisualMedia.ImageAndVideo)) }
        }
    }
}

/** Goes on when the page that began it is closed. */
@Composable
private fun rememberSendFiles(): (Transfers, List<Uri>) -> Unit {
    val logic = LocalLogic.current
    val scope = LocalAppScope.current
    val context = LocalContext.current.applicationContext
    return { transfers, files ->
        scope.launch {
            for (uri in files) {
                val file = describeFile(context, uri)
                logic.post { transfers.sendFile(file.name, file.source, file.size) }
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
    val percent = if (size > 0) (item.have * 100 / size).toInt() else 0
    return when (record.state) {
        TransferState.Waiting -> when {
            record.isPreparing -> resources.getString(R.string.transfer_preparing)
            percent > 0 -> resources.getString(R.string.transfer_paused, percent)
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
