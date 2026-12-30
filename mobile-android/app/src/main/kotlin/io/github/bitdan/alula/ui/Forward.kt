package io.github.bitdan.alula.ui

import android.content.Context
import android.net.Uri
import android.widget.Toast
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import io.github.bitdan.alula.R
import io.github.bitdan.alula.platform.LogicThread
import io.github.bitdan.alula.platform.UriSource
import io.github.bitdan.alula.platform.describeFile
import io.github.bitdan.alula.platform.preparePicture
import io.github.bitdan.alula.platform.sharedPictureUri
import io.github.bitdan.alula.platform.typeOf
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.PictureSize
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.PictureResult
import kotlinx.coroutines.launch

/** Originals are read only after the destination has been confirmed. */
class Forward(
    val text: String = "",
    val file: Pair<String, Uri>? = null,
    val pictures: List<ViewedPicture> = emptyList(),
    val source: PictureSource? = null,
) {
    val canSendToAgent = file == null || typeOf(file.first).startsWith("image/")
    val count = pictures.size + if (file == null) 0 else 1
}

val LocalForward = staticCompositionLocalOf<(Forward) -> Unit> { {} }

private class Destination(val computer: Computer, val name: String, val key: String? = null)

@Composable
fun ForwardHost(computers: List<PairedComputer>, content: @Composable () -> Unit) {
    var pending by remember { mutableStateOf<Forward?>(null) }
    val begin = remember { { message: Forward -> pending = message } }
    CompositionLocalProvider(LocalForward provides begin, content = content)
    pending?.let { ForwardSheet(it, computers) { pending = null } }
}

@Composable
private fun ForwardSheet(message: Forward, computers: List<PairedComputer>, close: () -> Unit) {
    val logic = LocalLogic.current
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val notice = rememberNotice()
    var chosen by remember { mutableStateOf<Destination?>(null) }
    var sending by remember { mutableStateOf(false) }
    val target = chosen
    val back: () -> Unit = { if (!sending) chosen = null }
    Sheet(stringResource(R.string.forward_to), { if (!sending) close() }, back.takeIf { target != null }) {
        SheetPage {
            val files = message.file?.first ?: if (message.count > 0) stringResource(R.string.transfer_files, message.count) else null
            Hint(listOfNotNull(message.text.take(200).ifBlank { null }, files).joinToString("\n"))
            if (target == null) {
                for (paired in computers) {
                    val computer = paired.computer
                    val name by computer.state.watch { it.name.ifEmpty { paired.addresses.first() } }
                    val tooOld by computer.transfers.state.watch { it.isTransferDisabled }
                    val sessions by computer.state.watch {
                        if (!message.canSendToAgent || it.access == Access.Read || (it.imageLimits?.count ?: 0) < message.count) {
                            emptyList()
                        } else {
                            it.sessions.filterNot { local -> local.isGone }
                        }
                    }
                    Group {
                        GroupRow(name, icon = R.drawable.ic_computer, enabled = !tooOld, note = if (tooOld) stringResource(R.string.transfer_disabled) else null) {
                            chosen = Destination(computer, name)
                        }
                    }
                    if (sessions.isNotEmpty()) {
                        Hint(stringResource(R.string.forward_agent))
                        Group {
                            GroupRows(sessions) { local ->
                                val session = local.session
                                GroupRow(session.title, note = placeOf(session), icon = R.drawable.ic_chats) {
                                    chosen = Destination(computer, "$name · ${session.title}\n${placeOf(session)}", local.key)
                                }
                            }
                        }
                    }
                }
            } else {
                Hint(target.name)
                MainButton(stringResource(if (sending) R.string.forwarding else R.string.send), enabled = !sending) {
                    if (!sending) {
                        sending = true
                        scope.launch {
                            if (sendForward(context, logic, target, message)) {
                                Toast.makeText(context, R.string.forwarded, Toast.LENGTH_SHORT).show()
                                close()
                            } else {
                                sending = false
                                notice(R.string.forward_failed)
                            }
                        }
                    }
                }
            }
        }
    }
}

private suspend fun sendForward(context: Context, logic: LogicThread, to: Destination, message: Forward): Boolean {
    val files = message.pictures.map { picture ->
        val result = message.source?.get(picture.entry, picture.image, PictureSize.Full) as? PictureResult.Got ?: return false
        val uri = sharedPictureUri(context, picture.image.id, result.data) ?: return false
        describeFile(context, uri)
    }.toMutableList()
    message.file?.let { (name, uri) -> files.add(io.github.bitdan.alula.platform.ChosenFile(name, null, UriSource(uri))) }
    val computer = to.computer
    if (to.key != null) {
        val prepared = files.map {
            val limit = computer.state.value.imageLimits?.bytes ?: return false
            preparePicture(context, (it.source as UriSource).uri, limit) ?: return false
        }
        val text = message.text.ifBlank { context.getString(R.string.look_at_images) }
        return logic.ask { it(computer.forwardMessage(to.key, text, prepared)) }
    }
    val transfers = computer.transfers
    val name = textFileName(context.getString(R.string.transfer_text_name))
    return logic.ask { done ->
        if (transfers.state.value.isTransferDisabled) {
            done(false)
        } else {
            if (message.text.isNotBlank()) transfers.sendText(message.text, name)
            files.forEach { transfers.sendFile(it.name, it.source, it.size) }
            done(true)
        }
    }
}
