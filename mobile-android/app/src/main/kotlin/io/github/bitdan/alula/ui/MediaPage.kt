package io.github.bitdan.alula.ui

import androidx.core.net.toUri
import androidx.compose.foundation.clickable
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import io.github.bitdan.alula.R
import io.github.bitdan.alula.platform.receivedThumbnail
import io.github.bitdan.alula.platform.receivedVideoThumbnail
import io.github.bitdan.alula.platform.typeOf
import io.github.bitdan.alula.protocol.TransferContent
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.TransferRecord
import io.github.bitdan.alula.sync.Transfers
import io.github.bitdan.alula.sync.ViewState
import java.time.ZoneId
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.withContext

@Composable
private fun MediaPage(
    empty: Boolean,
    close: () -> Unit,
    controls: @Composable () -> Unit,
    emptyLabel: Int,
    content: LazyGridScope.() -> Unit,
) {
    Dialog(close, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Surface(Modifier.fillMaxSize(), color = palette.background, contentColor = palette.text) {
            Column(Modifier.safeDrawingPadding()) {
                Row(Modifier.fillMaxWidth().padding(6.dp), verticalAlignment = Alignment.CenterVertically) {
                    SymbolButton(R.drawable.ic_back, stringResource(R.string.back), onClick = close)
                    Text(stringResource(R.string.browse_title), fontSize = 18.sp)
                }
                controls()
                HorizontalDivider(color = palette.border)
                LazyVerticalGrid(
                    GridCells.Adaptive(96.dp),
                    contentPadding = PaddingValues(12.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                    horizontalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    if (empty) item(span = { GridItemSpan(maxLineSpan) }) {
                        Hint(stringResource(emptyLabel), Modifier.fillMaxWidth().padding(vertical = 24.dp))
                    }
                    content()
                }
            }
        }
    }
}

class MediaState {
    var isOpen by mutableStateOf(false)
    var locate by mutableStateOf<String?>(null)

    fun showEntry(entry: String) {
        isOpen = false
        locate = entry
    }
}

val LocalMedia = compositionLocalOf<MediaState?> { null }

@Composable
fun AgentMedia(computer: Computer, sessionKey: String, media: MediaState) {
    val logic = LocalLogic.current
    val view by computer.state.watch { it.conversations[sessionKey] }
    val entries = view?.conversation?.entries.orEmpty()
    val outgoing by computer.state.watch(sessionKey) { state ->
        state.outbox.filter { it.sessionKey == sessionKey && it.images.isNotEmpty() }
    }
    val source = remember(computer, sessionKey) { PictureSource(logic, computer, sessionKey) }
    var viewed by remember { mutableStateOf<Pair<List<ViewedPicture>, Int>?>(null) }
    val pictures = Pictures(source, view?.state == ViewState.Current, loadsPictures(LocalPictureLoading.current, LocalContext.current)) { entry, index ->
        val waiting = outgoing.map { ChatItem.Outgoing("outgoing/${it.id}", it) }
        viewed = picturesFrom(entries, waiting, entry, index)
    }
    val withPictures = remember(entries) { entries.asReversed().filter { it.images.isNotEmpty() } }
    val search = rememberTextFieldState()
    val query = search.text.toString().trim()
    val hits by produceState<List<MessageHit>>(emptyList(), entries, query) {
        value = if (query.isEmpty()) emptyList() else withContext(Dispatchers.Default) {
            entries.asReversed().mapNotNull { ensureActive(); it.hit(query) }
        }
    }
    MediaPage(
        if (query.isEmpty()) withPictures.isEmpty() && outgoing.isEmpty() else hits.isEmpty(),
        { media.isOpen = false },
        { SearchBox(search, Modifier.padding(12.dp), stringResource(R.string.browse_messages)) },
        if (query.isEmpty()) R.string.media_empty else R.string.browse_empty,
    ) {
        if (query.isNotEmpty()) {
            items(hits, key = { it.id }, span = { GridItemSpan(maxLineSpan) }) { hit ->
                Text(hit.excerpt, Modifier.fillMaxWidth().clickable { media.showEntry(hit.id) }.padding(12.dp))
            }
        }
        if (query.isEmpty()) for (message in outgoing.asReversed()) {
            items(message.images.size, key = { "outgoing/${message.id}/$it" }) { index ->
                val image = message.images[index]
                Tile(pictures, message.id, image.picture, index, Modifier.aspectRatio(1f), image.thumbnail, null)
            }
        }
        if (query.isEmpty()) for (entry in withPictures) {
            items(entry.images.size, key = { "${entry.id}/$it" }) { index ->
                Tile(pictures, entry.id, entry.images[index], index, Modifier.aspectRatio(1f), null, null)
            }
        }
        if (view?.conversation?.more == true) item(span = { GridItemSpan(maxLineSpan) }) {
            val loading = view?.isLoadingEarlier == true
            PlainButton(stringResource(if (loading) R.string.loading_earlier else R.string.media_earlier), enabled = pictures.canLoad && !loading) {
                logic.post { computer.loadEarlier(sessionKey) }
            }
        }
    }
    viewed?.let { (all, start) -> PictureViewer(pictures, all, start, media::showEntry) { viewed = null } }
}

@Composable
fun DeviceMedia(transfers: Transfers, zone: ZoneId, quote: (String, String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    SymbolButton(R.drawable.ic_media, stringResource(R.string.browse_title)) { open = true }
    if (!open) return
    val records by transfers.state.watch { it.records }
    val search = rememberTextFieldState()
    val query = search.text.toString().trim()
    var kind by remember { mutableStateOf(MediaKind.All) }
    val results by produceState<List<TransferRecord>>(emptyList(), records, query, kind) {
        val filter = kind
        value = withContext(Dispatchers.Default) { records.asReversed().filter { ensureActive(); it.matchesMedia(filter, query) } }
    }
    val (pictures, files) = remember(results, query) {
        results.partition { query.isEmpty() && it.item.content is TransferContent.File && it.imageUri != null }
    }
    val onQuote: (String, String) -> Unit = { id, words -> open = false; quote(id, words) }
    MediaPage(
        results.isEmpty(), { open = false },
        {
            SearchBox(search, Modifier.padding(horizontal = 12.dp), stringResource(R.string.browse_device))
            MediaFilters(kind) { kind = it }
        },
        if (query.isEmpty()) R.string.browse_none else R.string.browse_empty,
    ) {
        items(pictures, key = { it.id }) { FileActions(it, transfers, onQuote) { modifier -> Thumbnail(it, modifier) } }
        items(files, key = { it.id }, span = { GridItemSpan(maxLineSpan) }) {
            RecordRow(it, transfers, onQuote, zone)
        }
    }
}

private val TransferRecord.imageUri
    get() = availableFile?.takeIf { !item.asFile && typeOf((item.content as TransferContent.File).name).startsWith("image/") }?.toUri()

internal val TransferRecord.videoUri
    get() = availableFile?.takeIf { !item.asFile && typeOf((item.content as TransferContent.File).name).startsWith("video/") }?.toUri()

@Composable
internal fun transferThumbnail(record: TransferRecord): android.graphics.Bitmap? {
    if (record.item.asFile) return null
    val video = record.videoUri
    val uri = video ?: record.imageUri ?: record.sentPreview?.let { java.io.File(it).toUri() } ?: return null
    val resolver = LocalContext.current.contentResolver
    return androidx.compose.runtime.key(record.id, uri) {
        produceState<android.graphics.Bitmap?>(null) {
            value = if (video != null) receivedVideoThumbnail(resolver, video, record.id)
                else receivedThumbnail(resolver, uri, record.id)
        }.value
    }
}

@Composable
private fun Thumbnail(record: TransferRecord, modifier: Modifier) {
    val name = (record.item.content as TransferContent.File).name
    Box(modifier.aspectRatio(1f).background(palette.card), contentAlignment = Alignment.Center) {
        val image = transferThumbnail(record)
        if (image == null) Text(name, maxLines = 2) else Image(image.asImageBitmap(), name, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
    }
}
