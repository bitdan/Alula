package io.github.bitdan.alula.ui

import android.Manifest
import android.content.ActivityNotFoundException
import android.content.pm.PackageManager
import android.graphics.BitmapFactory
import android.net.Uri
import android.util.Base64
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts.PickMultipleVisualMedia
import androidx.activity.result.contract.ActivityResultContracts.PickVisualMedia
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.activity.result.contract.ActivityResultContracts.TakePicture
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.core.net.toUri
import io.github.bitdan.alula.R
import io.github.bitdan.alula.platform.deletePhotos
import io.github.bitdan.alula.platform.newPhoto
import io.github.bitdan.alula.platform.preparePicture
import io.github.bitdan.alula.protocol.ImageLimits
import io.github.bitdan.alula.sync.LocalImage
import io.github.bitdan.alula.sync.PreparedImage
import kotlinx.coroutines.launch

// What a message can have besides its text.

/** A button that adds pictures, up to [room] more. [onAdd] is false when one could not be kept. */
@Composable
fun AddImages(limits: ImageLimits, room: Int, isAdding: Boolean, onAdding: (Boolean) -> Unit, notice: (Int) -> Unit, onAdd: suspend (List<PreparedImage>) -> Boolean) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var isOpen by remember { mutableStateOf(false) }
    // The system may end the app to make room for the camera, and brings it back with the result.
    var photo by rememberSaveable { mutableStateOf<String?>(null) }

    val add = { uris: List<Uri> ->
        if (uris.isNotEmpty()) {
            onAdding(true)
            scope.launch {
                try {
                    // One at a time: a photo takes a lot of memory once it is decoded.
                    val wanted = uris.take(room)
                    val prepared = wanted.mapNotNull { preparePicture(context, it, limits.bytes) }
                    val isKept = onAdd(prepared)
                    if (prepared.size < wanted.size || !isKept) notice(R.string.image_failed) else if (uris.size > room) notice(R.string.image_limit)
                } finally {
                    deletePhotos(context)
                    onAdding(false)
                }
            }
        }
    }
    val pick = rememberLauncherForActivityResult(PickMultipleVisualMedia(maxOf(2, limits.count.toInt()))) { add(it) }
    val camera = rememberLauncherForActivityResult(TakePicture()) { isTaken ->
        photo?.takeIf { isTaken }?.let { add(listOf(it.toUri())) } ?: deletePhotos(context)
        photo = null
    }
    val takePhoto = {
        val uri = newPhoto(context)
        photo = uri.toString()
        try {
            camera.launch(uri)
        } catch (_: ActivityNotFoundException) {
            notice(R.string.no_camera)
        }
    }
    val permission = rememberLauncherForActivityResult(RequestPermission()) { if (it) takePhoto() else notice(R.string.no_camera_access) }

    Box {
        SymbolButton(R.drawable.ic_add, stringResource(R.string.add_images), enabled = room > 0 && !isAdding) { isOpen = true }
        DropdownMenu(isOpen, { isOpen = false }, containerColor = palette.surface) {
            if (context.packageManager.hasSystemFeature(PackageManager.FEATURE_CAMERA_ANY)) {
                DropdownMenuItem({ Text(stringResource(R.string.take_photo)) }, {
                    isOpen = false
                    if (context.checkSelfPermission(Manifest.permission.CAMERA) == PackageManager.PERMISSION_GRANTED) takePhoto() else permission.launch(Manifest.permission.CAMERA)
                })
            }
            DropdownMenuItem({ Text(stringResource(R.string.choose_images)) }, {
                isOpen = false
                // The system's own picker hands over only what is chosen, so the album needs no permission.
                pick.launch(PickVisualMediaRequest(PickVisualMedia.ImageOnly, maxItems = maxOf(2, room), isOrderedSelection = true))
            })
        }
    }
}

/** Made on this device, and small enough to be decoded while drawing. */
fun decodePreview(base64: String): ImageBitmap? {
    val data = Base64.decode(base64, Base64.DEFAULT)
    return BitmapFactory.decodeByteArray(data, 0, data.size)?.asImageBitmap()
}

/** With [onRemove], each can be taken out again. */
@Composable
fun ImageStrip(images: List<LocalImage>, modifier: Modifier = Modifier, onRemove: ((LocalImage) -> Unit)? = null) {
    if (images.size > 1 && onRemove != null) {
        Text(stringResource(R.string.album_draft, images.size), Modifier.padding(horizontal = 8.dp), color = palette.muted, fontSize = 13.sp)
    }
    Row(modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
        images.forEachIndexed { index, image ->
            val picture = remember(image.id) { decodePreview(image.thumbnail) }
            Box(Modifier.size(72.dp).clip(RoundedCornerShape(10.dp)).background(palette.border)) {
                if (picture != null) Image(picture, stringResource(R.string.image, index + 1), Modifier.size(72.dp), contentScale = ContentScale.Crop)
                if (onRemove != null) {
                    Box(Modifier.align(Alignment.TopEnd).padding(2.dp).size(28.dp).background(palette.surface.copy(alpha = 0.85f), RoundedCornerShape(14.dp))) {
                        SymbolButton(R.drawable.ic_close, stringResource(R.string.remove_image, index + 1), Modifier.size(28.dp)) { onRemove(image) }
                    }
                }
            }
        }
    }
}

@Composable
fun Quotes(quotes: List<String>, onRemove: (Int) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
        quotes.forEachIndexed { index, quote ->
            Row(Modifier.fillMaxWidth().clip(RoundedCornerShape(10.dp)).background(palette.card), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.width(3.dp).height(40.dp).background(palette.accent))
                Text(quote, Modifier.weight(1f).padding(horizontal = 10.dp), color = palette.muted, fontSize = 13.sp, lineHeight = 18.sp, maxLines = 2, overflow = TextOverflow.Ellipsis)
                SymbolButton(R.drawable.ic_close, stringResource(R.string.remove_quote)) { onRemove(index) }
            }
        }
    }
}
