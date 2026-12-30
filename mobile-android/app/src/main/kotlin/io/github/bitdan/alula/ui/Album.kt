package io.github.bitdan.alula.ui

import androidx.compose.foundation.layout.padding
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.platform.savePicture
import io.github.bitdan.alula.protocol.EntryImage
import io.github.bitdan.alula.protocol.PictureSize
import io.github.bitdan.alula.sync.PictureResult
import kotlinx.coroutines.currentCoroutineContext
import kotlinx.coroutines.ensureActive
import kotlinx.coroutines.launch

/** Keep selection order. Give a landscape image its own row, pair narrower ones. */
internal data class AlbumRow(val start: Int, val first: Float, val second: Float?) {
    val aspect = second?.let { first + it } ?: first.coerceIn(1.15f, 2f)
}

private fun EntryImage.aspect(): Float {
    val (w, h) = when (this) {
        is EntryImage.Here -> width to height
        is EntryImage.Coming -> (width ?: 0) to (height ?: 0)
        is EntryImage.Missing -> return 1f
    }
    if (w <= 0 || h <= 0) return 1f
    return (w.toFloat() / h).coerceIn(0.7f, 1.75f)
}

internal fun albumRows(images: List<EntryImage>): List<AlbumRow> = buildList {
    var at = 0
    while (at < images.size) {
        val first = images[at].aspect()
        val second = images.getOrNull(at + 1)?.aspect()
        val solo = (images.size - at) % 2 == 1 && (second == null || first >= 1.25f)
        add(AlbumRow(at, first, if (solo) null else second))
        at += if (solo) 1 else 2
    }
}

internal fun albumOriginals(all: List<ViewedPicture>, entry: String) =
    all.filter { it.entry == entry }.distinctBy { it.image.id }

/** Keep only one original in flight. A failed download or write leaves that item for retry. */
internal suspend fun saveAlbum(
    pending: List<ViewedPicture>,
    fetch: suspend (ViewedPicture) -> ByteArray?,
    write: suspend (String, ByteArray) -> Boolean,
    progress: (Int) -> Unit,
    saved: (String) -> Unit,
) {
    pending.forEachIndexed { index, picture ->
        currentCoroutineContext().ensureActive()
        progress(index + 1)
        val data = fetch(picture) ?: return@forEachIndexed
        currentCoroutineContext().ensureActive()
        if (write(picture.image.id, data)) saved(picture.image.id)
    }
}

@Composable
internal fun AlbumSave(
    pictures: Pictures, all: List<ViewedPicture>, entry: String, enabled: Boolean,
    saved: Set<String>, onSaved: (String) -> Unit, busy: (Boolean) -> Unit,
) {
    val originals = remember(all, entry) { albumOriginals(all, entry) }
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var attempted by remember { mutableStateOf(emptySet<String>()) }
    var saving by remember { mutableStateOf<Pair<Int, Int>?>(null) }
    val progress = saving
    if (progress != null) {
        Text(stringResource(R.string.album_saving, progress.first, progress.second), Modifier.padding(horizontal = 14.dp, vertical = 10.dp), color = Color.White)
        return
    }
    if (originals.size < 2) return
    val pending = originals.filterNot { it.image.id in saved }
    if (pending.isEmpty()) {
        Text(stringResource(R.string.album_done, originals.size, originals.size), Modifier.padding(horizontal = 14.dp, vertical = 10.dp), color = Color.White)
        return
    }
    val label = if (entry in attempted) {
        stringResource(R.string.album_retry, originals.size - pending.size, pending.size)
    } else {
        stringResource(R.string.album_save, pending.size)
    }
    PlainButton(label, enabled = enabled, color = if (enabled) Color.White else Color.Gray) {
        busy(true)
        attempted = attempted + entry
        scope.launch {
            try {
                saveAlbum(
                    pending,
                    fetch = { (pictures.source.get(it.entry, it.image, PictureSize.Full) as? PictureResult.Got)?.data },
                    write = { id, data -> savePicture(context, id, data) },
                    progress = { saving = it to pending.size },
                    saved = onSaved,
                )
            } finally {
                saving = null
                busy(false)
            }
        }
    }
}
