package io.github.bitdan.alula.ui

import android.net.Uri
import androidx.core.net.toUri
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.CreateDocument
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Box
import androidx.compose.material3.DropdownMenu
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import io.github.bitdan.alula.R
import io.github.bitdan.alula.platform.OpenResult
import io.github.bitdan.alula.platform.openReceived
import io.github.bitdan.alula.platform.saveReceivedPicture
import io.github.bitdan.alula.platform.shareReceived
import io.github.bitdan.alula.platform.typeOf
import io.github.bitdan.alula.protocol.TransferContent
import io.github.bitdan.alula.protocol.TransferState
import io.github.bitdan.alula.sync.TransferRecord
import io.github.bitdan.alula.sync.Transfers
import io.github.bitdan.alula.sync.safeFileName
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

val TransferRecord.availableFile: String?
    get() = place?.takeIf { state == TransferState.Done && it.isNotBlank() }

@Composable
fun FileActions(record: TransferRecord, transfers: Transfers, quote: (String, String) -> Unit, content: @Composable (Modifier) -> Unit) {
    val name = safeFileName((record.item.content as TransferContent.File).name)
    val place = record.availableFile
    val context = LocalContext.current
    val scope = LocalAppScope.current
    val notice = rememberNotice()
    val copy = rememberCopy()
    val forward = LocalForward.current
    val logic = LocalLogic.current
    var open by remember { mutableStateOf(false) }
    val close = { open = false }
    val show = { share: Boolean ->
        scope.launch {
            val result = if (share) shareReceived(context, place.orEmpty(), name) else openReceived(context, place.orEmpty(), name)
            when (result) {
                OpenResult.Opened -> Unit
                OpenResult.Missing -> notice(R.string.transfer_file_missing)
                OpenResult.NoApp -> notice(R.string.transfer_no_app)
            }
        }
        Unit
    }
    val save = rememberSaveAs(typeOf(name), place?.toUri())
    Box {
        content(Modifier.combinedClickable(
            onLongClickLabel = stringResource(R.string.message_menu),
            onLongClick = { open = true },
            onClick = { if (place == null) open = true else show(false) },
        ))
        DropdownMenu(open, close, containerColor = palette.surface) {
            if (place != null) {
                MenuItem(R.string.transfer_open, onClose = close) { show(false) }
                MenuItem(R.string.transfer_share, onClose = close) { show(true) }
            }
            MenuItem(R.string.quote, onClose = close) { quote(record.id, name) }
            MenuItem(R.string.copy, onClose = close) { copy(name) }
            if (place != null) {
                MenuItem(R.string.forward, onClose = close) { forward(Forward(file = name to place.toUri())) }
                if (typeOf(name).startsWith("image/")) {
                    MenuItem(R.string.picture_save, onClose = close) {
                        scope.launch {
                            val saved = saveReceivedPicture(context, name, place.toUri())
                            notice(if (saved) R.string.picture_saved else R.string.picture_not_saved)
                        }
                    }
                }
                MenuItem(R.string.save_as, onClose = close) { save(name) }
            }
            if (!record.state.isOver && record.state != TransferState.Unknown) {
                MenuItem(R.string.cancel, onClose = close) { logic.post { transfers.cancel(record.id) } }
            }
        }
    }
}

@Composable
private fun rememberSaveAs(mime: String, source: Uri?): (String) -> Unit {
    val resolver = LocalContext.current.contentResolver
    val notice = rememberNotice()
    val scope = LocalAppScope.current
    val save = rememberLauncherForActivityResult(CreateDocument(mime)) { target ->
        if (target != null && source != null && target != source) scope.launch {
            val saved = withContext(Dispatchers.IO) {
                runCatching {
                    checkNotNull(resolver.openInputStream(source)).use { input ->
                        checkNotNull(resolver.openOutputStream(target, "wt")).use { output -> input.copyTo(output) }
                    }
                }.isSuccess
            }
            if (!saved) notice(R.string.save_failed)
        }
    }
    return { save.launch(it) }
}
