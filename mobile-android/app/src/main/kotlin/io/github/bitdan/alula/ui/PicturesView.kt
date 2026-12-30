package io.github.bitdan.alula.ui

import android.content.ClipData
import android.graphics.Bitmap
import android.util.LruCache
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.toClipEntry
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.min
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.platform.LogicThread
import io.github.bitdan.alula.platform.decodePicture
import io.github.bitdan.alula.protocol.EntryImage
import io.github.bitdan.alula.protocol.PictureLoss
import io.github.bitdan.alula.protocol.PictureSize
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.PictureResult
import io.github.bitdan.alula.platform.savePicture
import io.github.bitdan.alula.platform.sharedPictureUri
import kotlinx.coroutines.launch

// The pictures in the bubble of a question.

/** The longer side of what a tile shows, the same as on the computer. */
private const val THUMB_EDGE = 480
private const val THUMB_MEMORY = 32 * 1024 * 1024

/** Decoded ones by id. A message that has just arrived shows the same picture without a gap. */
private val thumbs = object : LruCache<String, Bitmap>(THUMB_MEMORY) {
    override fun sizeOf(key: String, value: Bitmap) = value.allocationByteCount
}

/** Those of one conversation. A message that has not arrived yet stands for its entry. */
class PictureSource(private val logic: LogicThread, private val computer: Computer, private val sessionKey: String) {
    suspend fun get(entry: String, image: EntryImage.Here, size: PictureSize, progress: ((Int) -> Unit)? = null): PictureResult =
        logic.ask { computer.getPicture(sessionKey, entry, image, size, progress, it) }

    /** Only from this device. */
    suspend fun kept(image: EntryImage.Here, size: PictureSize): ByteArray? = logic.ask { it(computer.keptPicture(image, size)) }
}

/** [canLoad]: the computer can be asked right now. [isAutomatic]: it is asked without a tap. */
class Pictures(val source: PictureSource, val canLoad: Boolean, val isAutomatic: Boolean, val open: (entry: String, index: Int) -> Unit)

@Composable
fun rememberPictureAction(): (PictureSource, ViewedPicture, Boolean) -> Unit {
    val scope = LocalAppScope.current
    val context = LocalContext.current
    val clipboard = LocalClipboard.current
    val notice = rememberNotice()
    return { source, picture, copy ->
        scope.launch {
            val image = picture.image
            val result = source.get(picture.entry, image, PictureSize.Full)
            when {
                result !is PictureResult.Got -> notice(nothingFor(result).reason)
                copy -> {
                    val uri = sharedPictureUri(context, image.id, result.data)
                    if (uri == null) notice(R.string.copy_failed) else clipboard.setClipEntry(ClipData.newUri(context.contentResolver, null, uri).toClipEntry())
                }
                savePicture(context, image.id, result.data) -> android.widget.Toast.makeText(context, R.string.picture_saved, android.widget.Toast.LENGTH_SHORT).show()
                else -> notice(R.string.picture_not_saved)
            }
        }
    }
}

val LocalPictures = staticCompositionLocalOf<Pictures?> { null }

sealed interface Shown {
    data object Loading : Shown

    class Picture(val bitmap: Bitmap) : Shown

    /** [canRetry]: another try may help. */
    data class Nothing(val reason: Int, val canRetry: Boolean = false) : Shown
}

fun reasonOf(why: PictureLoss) = if (why == PictureLoss.Gone) R.string.picture_gone else R.string.picture_broken

fun nothingFor(result: PictureResult): Shown.Nothing = when (result) {
    is PictureResult.Missing -> Shown.Nothing(reasonOf(result.why))
    PictureResult.Offline -> Shown.Nothing(R.string.picture_offline, canRetry = true)
    else -> Shown.Nothing(R.string.picture_failed, canRetry = true)
}

fun thumbInMemory(id: String): Bitmap? = thumbs[id]

/** From memory at once, otherwise from this device or the computer. Tried again once there is a connection. */
@Composable
private fun rememberThumb(pictures: Pictures, entry: String, image: EntryImage.Here, attempt: Int): Shown {
    var shown by remember(image.id) { mutableStateOf(thumbs[image.id]?.let(Shown::Picture) ?: Shown.Loading) }
    LaunchedEffect(image.id, pictures.canLoad, pictures.isAutomatic, attempt) {
        if (shown is Shown.Picture) return@LaunchedEffect
        // Not over a network that costs something, unless the user asks for it.
        val isWanted = pictures.isAutomatic || attempt > 0
        val kept = if (isWanted) null else pictures.source.kept(image, PictureSize.Thumb) ?: return@LaunchedEffect Unit.also { shown = Shown.Nothing(R.string.picture_tap, canRetry = true) }
        shown = when (val result = kept?.let(PictureResult::Got) ?: pictures.source.get(entry, image, PictureSize.Thumb)) {
            is PictureResult.Got -> {
                val bitmap = decodePicture(result.data, THUMB_EDGE)
                if (bitmap == null) Shown.Nothing(R.string.picture_broken) else Shown.Picture(bitmap.also { thumbs.put(image.id, it) })
            }
            // The conversation is still being opened, and this runs again after that.
            PictureResult.Failed if !pictures.canLoad -> Shown.Loading
            else -> nothingFor(result)
        }
    }
    return shown
}

private val Gap = 3.dp
private val TileShape = RoundedCornerShape(13.dp)

/** [previews]: small ones in base64 to show at once, for pictures of this device.
 *
 * One large, or rows fitted to the pictures. The space is there before the pictures are.
 */
@Composable
fun PictureTiles(entry: String, images: List<EntryImage>, room: Dp, onLongClick: ((Int) -> Unit)? = null, previews: List<String> = emptyList()) {
    val pictures = LocalPictures.current ?: return
    val tile = @Composable { index: Int, width: Dp, height: Dp -> Tile(pictures, entry, images[index], index, Modifier.width(width).height(height), previews.getOrNull(index), onLongClick?.let { action -> { action(index) } }) }
    if (images.size == 1) {
        val width = min(room, 230.dp)
        return tile(0, width, width * 0.75f)
    }
    val width = min(room, 263.dp)
    Column(verticalArrangement = Arrangement.spacedBy(Gap)) {
        for (row in albumRows(images)) {
            if (row.second == null) {
                tile(row.start, width, width / row.aspect)
            } else {
                val height = (width - Gap) / row.aspect
                Row(horizontalArrangement = Arrangement.spacedBy(Gap)) {
                    tile(row.start, height * row.first, height)
                    tile(row.start + 1, height * row.second, height)
                }
            }
        }
    }
}

@Composable
internal fun Tile(pictures: Pictures, entry: String, image: EntryImage, index: Int, modifier: Modifier, preview: String?, onLongClick: (() -> Unit)?) {
    var attempt by remember { mutableIntStateOf(0) }
    val shown = when (image) {
        is EntryImage.Here -> rememberThumb(pictures, entry, image, attempt)
        is EntryImage.Coming -> Shown.Loading
        is EntryImage.Missing -> Shown.Nothing(reasonOf(image.why))
    }
    val label = stringResource(R.string.image, index + 1)
    val click = {
        if (shown is Shown.Nothing && shown.canRetry && pictures.canLoad) attempt += 1 else if (image is EntryImage.Here) pictures.open(entry, index)
    }
    Box(
        modifier
            .clip(TileShape)
            .background(palette.border)
            .combinedClickable(role = Role.Button, onLongClick = onLongClick, onClick = click)
            .semantics { contentDescription = label },
        Alignment.Center,
    ) {
        when (shown) {
            is Shown.Picture -> Image(remember(shown.bitmap) { shown.bitmap.asImageBitmap() }, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop)
            is Shown.Nothing -> Text(stringResource(shown.reason), Modifier.padding(8.dp), color = palette.muted, fontSize = 12.sp, lineHeight = 17.sp, textAlign = TextAlign.Center)
            Shown.Loading -> if (preview != null) remember(preview) { decodePreview(preview) }?.let { Image(it, null, Modifier.fillMaxSize(), contentScale = ContentScale.Crop) }
        }
    }
}
