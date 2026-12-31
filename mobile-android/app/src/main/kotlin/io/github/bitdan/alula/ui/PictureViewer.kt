package io.github.bitdan.alula.ui

import android.content.ClipData
import android.graphics.Bitmap
import android.text.format.Formatter
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.gestures.awaitEachGesture
import androidx.compose.foundation.gestures.awaitFirstDown
import androidx.compose.foundation.gestures.calculateCentroid
import androidx.compose.foundation.gestures.calculatePan
import androidx.compose.foundation.gestures.calculateZoom
import androidx.compose.foundation.gestures.detectTapGestures
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clipToBounds
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.graphicsLayer
import androidx.compose.ui.input.pointer.PointerEventPass
import androidx.compose.ui.input.pointer.pointerInput
import androidx.compose.ui.input.pointer.positionChanged
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalClipboard
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.platform.toClipEntry
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.unit.toSize
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.compose.ui.window.DialogWindowProvider
import androidx.core.view.WindowCompat
import io.github.bitdan.alula.R
import io.github.bitdan.alula.platform.decodePicture
import io.github.bitdan.alula.platform.savePicture
import io.github.bitdan.alula.platform.sharePicture
import io.github.bitdan.alula.platform.sharedPictureUri
import io.github.bitdan.alula.protocol.EntryImage
import io.github.bitdan.alula.protocol.PictureSize
import io.github.bitdan.alula.sync.PictureResult
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

/** One picture of a conversation, and the entry that lists it. */
class ViewedPicture(val entry: String, val image: EntryImage.Here)

private const val MAX_ZOOM = 8f
private const val TAP_ZOOM = 2.5f

/** What a page has loaded: the picture to look at, and its file for the album and other apps. */
private class LoadedPicture(val bitmap: Bitmap, val data: ByteArray)

/** Pictures of the conversation above everything else, from [start] on. */
@Composable
fun PictureViewer(pictures: Pictures, all: List<ViewedPicture>, start: Int, locate: (String) -> Unit, onClose: () -> Unit) {
    val forward = LocalForward.current
    val context = LocalContext.current
    val clipboard = LocalClipboard.current
    val scope = rememberCoroutineScope()
    val pager = rememberPagerState(start) { all.size }
    val zoom = remember(pager.settledPage) { Zoom() }
    var loaded by remember { mutableStateOf<Pair<String, LoadedPicture>?>(null) }
    var message by remember { mutableStateOf<Int?>(null) }
    var isBusy by remember { mutableStateOf(false) }
    var saved by remember { mutableStateOf(emptySet<String>()) }
    LaunchedEffect(message) {
        if (message == null) return@LaunchedEffect
        delay(2500)
        message = null
    }
    val current = all[pager.currentPage].image
    LaunchedEffect(pager.settledPage) {
        if (loaded?.first != all[pager.settledPage].image.id) loaded = null
    }
    val file = loaded?.takeIf { it.first == current.id && !pager.isScrollInProgress }?.second
    val act = { success: Int?, failure: Int, action: suspend (ByteArray) -> Boolean ->
        if (file != null && !isBusy) {
            isBusy = true
            scope.launch {
                message = if (action(file.data)) success else failure
                isBusy = false
            }
        }
    }
    Dialog(onClose, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        val view = LocalView.current
        SideEffect {
            val window = (view.parent as? DialogWindowProvider)?.window ?: return@SideEffect
            WindowCompat.getInsetsController(window, view).apply {
                isAppearanceLightStatusBars = false
                isAppearanceLightNavigationBars = false
            }
        }
        Box(Modifier.fillMaxSize().background(Color.Black)) {
            HorizontalPager(pager, Modifier.fillMaxSize(), beyondViewportPageCount = 1, userScrollEnabled = !zoom.isZoomed) { page ->
                val isCurrent = page == pager.settledPage
                Page(pictures, all[page], if (isCurrent) zoom else null) { loaded = all[page].image.id to it }
            }
            Row(Modifier.align(Alignment.TopCenter).background(Shade).fillMaxWidth().safeDrawingPadding().padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
                Text(
                    stringResource(R.string.picture_details, current.width, current.height, Formatter.formatShortFileSize(context, current.bytes)),
                    Modifier.weight(1f), Color.White, fontSize = 14.sp,
                )
                PlainButton(stringResource(R.string.media_locate), color = Color.White) {
                    onClose()
                    locate(all[pager.currentPage].entry)
                }
                IconButton(onClose) { Icon(painterResource(R.drawable.ic_close), stringResource(R.string.close), tint = Color.White) }
            }
            Column(Modifier.align(Alignment.BottomCenter).safeDrawingPadding().padding(bottom = 12.dp), Arrangement.spacedBy(12.dp), Alignment.CenterHorizontally) {
                message?.let {
                    val shape = RoundedCornerShape(10.dp)
                    Text(stringResource(it), Modifier.semantics { liveRegion = LiveRegionMode.Polite }.background(Button, shape).padding(horizontal = 12.dp, vertical = 8.dp), Color.White, fontSize = 14.sp)
                }
                Box(Modifier.background(Button, RoundedCornerShape(24.dp))) {
                    AlbumSave(pictures, all, all[pager.currentPage].entry, !isBusy && !pager.isScrollInProgress,
                        saved, { saved = saved + it }, { isBusy = it })
                }
                if (all.size > 1) {
                    Row(Modifier.background(Button, RoundedCornerShape(24.dp)), verticalAlignment = Alignment.CenterVertically) {
                        val page = pager.currentPage
                        val still = !pager.isScrollInProgress
                        IconButton({ scope.launch { pager.animateScrollToPage(page - 1) } }, enabled = still && page > 0) {
                            Icon(painterResource(R.drawable.ic_back), stringResource(R.string.picture_previous), tint = if (page > 0) Color.White else Color.Gray)
                        }
                        Text(stringResource(R.string.picture_place, page + 1, all.size), color = Color.White, fontSize = 14.sp)
                        IconButton({ scope.launch { pager.animateScrollToPage(page + 1) } }, enabled = still && page < all.lastIndex) {
                            Icon(painterResource(R.drawable.ic_back), stringResource(R.string.picture_next), Modifier.rotate(180f), tint = if (page < all.lastIndex) Color.White else Color.Gray)
                        }
                    }
                }
                Row(Modifier.background(Button, RoundedCornerShape(24.dp)).padding(horizontal = 6.dp), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
                    val color = if (file == null || isBusy) Color.Gray else Color.White
                    IconButton({
                        act(R.string.copied, R.string.copy_failed) { bytes ->
                            val uri = sharedPictureUri(context, current.id, bytes) ?: return@act false
                            try {
                                clipboard.setClipEntry(ClipData.newUri(context.contentResolver, null, uri).toClipEntry())
                                true
                            } catch (_: SecurityException) {
                                false
                            }
                        }
                    }, enabled = file != null && !isBusy) {
                        Icon(painterResource(R.drawable.ic_copy), stringResource(R.string.copy_image), tint = color)
                    }
                    PlainButton(stringResource(R.string.forward), enabled = file != null && !isBusy, color = color) {
                        forward(Forward(pictures = listOf(all[pager.currentPage]), source = pictures.source))
                    }
                    PlainButton(stringResource(R.string.picture_save), enabled = file != null && !isBusy, color = color) {
                        act(R.string.picture_saved, R.string.picture_not_saved) {
                            savePicture(context, current.id, it).also { ok -> if (ok) saved = saved + current.id }
                        }
                    }
                    PlainButton(stringResource(R.string.picture_share), enabled = file != null && !isBusy, color = color) {
                        act(null, R.string.picture_not_shared) { sharePicture(context, current.id, it) }
                    }
                }
            }
        }
    }
}

private val Shade = Color(0x66000000)
private val Button = Color(0xcc2a2a2a)

/** The small one until the large one is there, and instead of it without a connection. */
@Composable
private fun Page(pictures: Pictures, picture: ViewedPicture, zoom: Zoom?, onLoaded: (LoadedPicture) -> Unit) {
    val image = picture.image
    var shown by remember(image.id) { mutableStateOf<Shown>(thumbInMemory(image.id)?.let(Shown::Picture) ?: Shown.Loading) }
    var problem by remember(image.id) { mutableStateOf<Shown.Nothing?>(null) }
    var loaded by remember(image.id) { mutableStateOf<LoadedPicture?>(null) }
    var attempt by remember { mutableIntStateOf(0) }
    val isCurrent = zoom != null
    var percent by remember(image.id, isCurrent, pictures.canLoad, attempt) { mutableStateOf<Int?>(null) }
    LaunchedEffect(image.id, isCurrent, pictures.canLoad, attempt) {
        if (!isCurrent) {
            // An adjacent page needs only a local preview. Never fetch an unseen original.
            if (loaded != null) {
                loaded = null
                shown = thumbInMemory(image.id)?.let(Shown::Picture) ?: Shown.Loading
            }
            problem = null
            if (shown !is Shown.Picture) {
                pictures.source.kept(image, PictureSize.Thumb)?.let { bytes ->
                    decodePicture(bytes, 480)?.let { shown = Shown.Picture(it) }
                }
            }
            return@LaunchedEffect
        }
        loaded?.let { return@LaunchedEffect onLoaded(it) }
        problem = null
        if (shown !is Shown.Picture) {
            val small = pictures.source.get(picture.entry, image, PictureSize.Thumb)
            if (small is PictureResult.Got) decodePicture(small.data, 480)?.let { shown = Shown.Picture(it) }
        }
        val result = pictures.source.get(picture.entry, image, PictureSize.Full) { value ->
            launch { percent = value }
        }
        val bitmap = (result as? PictureResult.Got)?.let { decodePicture(it.data) }
        if (bitmap != null) {
            shown = Shown.Picture(bitmap)
            loaded = LoadedPicture(bitmap, result.data).also(onLoaded)
        } else {
            problem = if (result is PictureResult.Got) Shown.Nothing(R.string.picture_broken) else nothingFor(result)
        }
    }
    val bitmap = (shown as? Shown.Picture)?.bitmap
    Box(Modifier.fillMaxSize().clipToBounds().then(if (zoom == null) Modifier else Modifier.zoomable(zoom)), Alignment.Center) {
        if (bitmap != null) {
            ZoomedBitmap(bitmap, zoom)
        }
        val trouble = problem
        if (trouble != null) {
            Column(Modifier.padding(24.dp).background(Button, RoundedCornerShape(10.dp)).padding(12.dp), horizontalAlignment = Alignment.CenterHorizontally) {
                Text(stringResource(if (bitmap != null && trouble.canRetry) R.string.picture_only_small else trouble.reason), color = Color.White, fontSize = 14.sp)
                if (trouble.canRetry && pictures.canLoad) PlainButton(stringResource(R.string.picture_retry), color = Color.White) { attempt += 1 }
            }
        } else if (loaded == null) {
            val label = percent?.let { stringResource(R.string.picture_downloading, it) } ?: stringResource(R.string.loading)
            Text(label, Modifier.background(Button, RoundedCornerShape(10.dp)).padding(horizontal = 12.dp, vertical = 8.dp), Color.White, fontSize = 14.sp)
        }
    }
}


@Composable
internal fun FilePicture(preview: String) {
    var shown by remember(preview) { mutableStateOf<Shown>(Shown.Loading) }
    val zoom = remember(preview) { Zoom() }
    LaunchedEffect(preview) {
        val data = try {
            java.util.Base64.getDecoder().decode(preview)
        } catch (_: IllegalArgumentException) {
            null
        }
        val decoded = data?.takeIf { it.size <= 256 * 1024 }?.let { decodePicture(it) }
        shown = if (decoded == null) Shown.Nothing(R.string.picture_broken) else Shown.Picture(decoded)
    }
    Box(Modifier.fillMaxSize().clipToBounds().zoomable(zoom), Alignment.Center) {
        when (val state = shown) {
            is Shown.Picture -> ZoomedBitmap(state.bitmap, zoom)
            is Shown.Nothing -> Hint(stringResource(state.reason))
            Shown.Loading -> androidx.compose.material3.CircularProgressIndicator()
        }
    }
}

@Composable
private fun ZoomedBitmap(bitmap: Bitmap, zoom: Zoom?) {
    val layer = if (zoom == null) Modifier else Modifier.graphicsLayer {
        scaleX = zoom.scale
        scaleY = zoom.scale
        translationX = zoom.offset.x
        translationY = zoom.offset.y
    }
    Image(remember(bitmap) { bitmap.asImageBitmap() }, stringResource(R.string.picture), Modifier.fillMaxSize().then(layer), contentScale = ContentScale.Fit)
    SideEffect { zoom?.picture = Size(bitmap.width.toFloat(), bitmap.height.toFloat()) }
}

/** How far a page is enlarged, around its middle, and where it was moved to. */
internal class Zoom {
    var scale by mutableFloatStateOf(1f)
        private set
    var offset by mutableStateOf(Offset.Zero)
        private set
    val isZoomed get() = scale > 1.01f
    var page = Size.Zero
        set(value) {
            field = value
            keepInside()
        }
    var picture = Size.Zero
        set(value) {
            field = value
            keepInside()
        }

    /** [at] stays where it is under the fingers. */
    fun change(by: Float, at: Offset, pan: Offset) {
        val next = (scale * by).coerceIn(1f, MAX_ZOOM)
        if (next == 1f) {
            scale = 1f
            offset = Offset.Zero
            return
        }
        val fromMiddle = at - Offset(page.width / 2, page.height / 2)
        offset = (offset - fromMiddle) * (next / scale) + fromMiddle + pan
        scale = next
        keepInside()
    }

    /** No edge of the picture comes further in than the edge of the page. */
    private fun keepInside() {
        if (page.isEmpty() || picture.isEmpty()) return
        val fit = minOf(page.width / picture.width, page.height / picture.height) * scale
        val x = maxOf(0f, (picture.width * fit - page.width) / 2)
        val y = maxOf(0f, (picture.height * fit - page.height) / 2)
        offset = Offset(offset.x.coerceIn(-x, x), offset.y.coerceIn(-y, y))
    }
}

/** Two fingers enlarge it. Then one finger moves it, and before that it turns the pages. */
private fun Modifier.zoomable(zoom: Zoom): Modifier = this
    .onSizeChanged { zoom.page = it.toSize() }
    .pointerInput(zoom) {
        detectTapGestures(onDoubleTap = { zoom.change(if (zoom.isZoomed) 0f else TAP_ZOOM, it, Offset.Zero) })
    }
    .pointerInput(zoom) {
        awaitEachGesture {
            awaitFirstDown(requireUnconsumed = false, pass = PointerEventPass.Initial)
            var moved = Offset.Zero
            var isMoving = false
            do {
                // Before the pager sees it.
                val event = awaitPointerEvent(PointerEventPass.Initial)
                val fingers = event.changes.count { it.pressed }
                val pan = event.calculatePan()
                moved += pan
                if (fingers > 1 || moved.getDistance() > viewConfiguration.touchSlop) isMoving = true
                if (isMoving && (fingers > 1 || zoom.isZoomed)) {
                    val at = event.calculateCentroid(useCurrent = false)
                    if (at != Offset.Unspecified) zoom.change(event.calculateZoom(), at, pan)
                    event.changes.forEach { if (it.positionChanged()) it.consume() }
                }
            } while (event.changes.any { it.pressed })
        }
    }
