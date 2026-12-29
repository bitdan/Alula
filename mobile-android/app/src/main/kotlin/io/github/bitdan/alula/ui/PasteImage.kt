package io.github.bitdan.alula.ui

import android.content.ClipboardManager
import android.content.ContentResolver
import android.graphics.Bitmap
import android.webkit.MimeTypeMap
import androidx.compose.foundation.Image
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.platform.UriSource
import io.github.bitdan.alula.platform.pastePreview
import io.github.bitdan.alula.sync.Transfers
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

private class PastedImage(val source: UriSource, val name: String, val preview: Bitmap)

/** Only mounted after the user chooses Paste. Confirm the same URI even if the clipboard changes. */
@Composable
internal fun PasteImage(transfers: Transfers, close: () -> Unit) {
    val logic = LocalLogic.current
    val context = LocalContext.current
    var image by remember { mutableStateOf<PastedImage?>(null) }
    var loading by remember { mutableStateOf(true) }
    LaunchedEffect(Unit) {
        val clip = runCatching { context.getSystemService(ClipboardManager::class.java)?.primaryClip }.getOrNull()
        val uri = clip?.takeIf { it.itemCount > 0 }?.getItemAt(0)?.uri
        if (uri != null && uri.scheme == ContentResolver.SCHEME_CONTENT) {
            val resolver = context.contentResolver
            val extension = withContext(Dispatchers.IO) {
                val mime = runCatching { resolver.getType(uri) }.getOrNull()
                if (mime?.startsWith("image/") == true) MimeTypeMap.getSingleton().getExtensionFromMimeType(mime) else null
            }
            if (extension != null) {
                val now = System.currentTimeMillis()
                val name = "image-$now.$extension"
                pastePreview(resolver, uri)?.let { image = PastedImage(UriSource(uri), name, it) }
            }
        }
        loading = false
    }
    val selected = image
    AlertDialog(
        onDismissRequest = close,
        title = { Text(stringResource(R.string.transfer_paste_image)) },
        text = {
            when {
                loading -> CircularProgressIndicator()
                selected == null -> Text(stringResource(R.string.transfer_no_image))
                else -> Image(selected.preview.asImageBitmap(), selected.name, Modifier.fillMaxWidth().heightIn(max = 320.dp))
            }
        },
        confirmButton = {
            if (selected != null) PlainButton(stringResource(R.string.send)) {
                close()
                logic.post { transfers.sendFile(selected.name, selected.source, null) }
            }
        },
        dismissButton = { PlainButton(stringResource(R.string.cancel), onClick = close) },
        containerColor = palette.surface,
    )
}
