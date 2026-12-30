package io.github.bitdan.alula.ui

import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material3.FilterChip
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.markdown.plainLinkSpans
import io.github.bitdan.alula.platform.typeOf
import io.github.bitdan.alula.protocol.Entry
import io.github.bitdan.alula.protocol.TransferContent
import io.github.bitdan.alula.sync.TransferRecord
import io.github.bitdan.alula.sync.safeFileName

internal enum class MediaKind(val label: Int) {
    All(R.string.browse_all),
    Pictures(R.string.browse_photos),
    Videos(R.string.browse_videos),
    Files(R.string.browse_files),
    Links(R.string.browse_links),
}

@Composable
internal fun MediaFilters(selected: MediaKind, select: (MediaKind) -> Unit) {
    Row(Modifier.horizontalScroll(rememberScrollState()).padding(horizontal = 12.dp), Arrangement.spacedBy(8.dp)) {
        for (kind in MediaKind.entries) {
            FilterChip(kind == selected, { select(kind) }, { Text(stringResource(kind.label)) })
        }
    }
}

internal fun TransferRecord.matchesMedia(kind: MediaKind, query: String): Boolean = when (val content = item.content) {
    is TransferContent.File -> {
        val name = safeFileName(content.name)
        val category = if (item.asFile) MediaKind.Files else when (typeOf(name).substringBefore('/')) {
            "image" -> MediaKind.Pictures
            "video" -> MediaKind.Videos
            else -> MediaKind.Files
        }
        (kind == MediaKind.All || kind == category) && name.contains(query, ignoreCase = true)
    }
    is TransferContent.Text -> when (kind) {
        MediaKind.All -> query.isNotEmpty() && content.text.contains(query, ignoreCase = true)
        MediaKind.Links -> content.text.contains(query, ignoreCase = true) && plainLinkSpans(content.text).any { it.link != null }
        else -> false
    }
    TransferContent.Unknown -> false
}

internal data class MessageHit(val id: String, val excerpt: String)

internal fun Entry.hit(query: String): MessageHit? {
    for (field in listOfNotNull(text, tool?.title, tool?.result, tool?.detail)) {
        val index = field.indexOf(query, ignoreCase = true)
        if (index < 0) continue
        var start = (index - 32).coerceAtLeast(0)
        if (start > 0 && field[start].isLowSurrogate()) start--
        var end = (index + 120).coerceAtMost(field.length)
        if (end < field.length && field[end].isLowSurrogate()) end--
        val excerpt = field.substring(start, end).replace('\n', ' ').replace('\r', ' ')
        return MessageHit(id, (if (start > 0) "…" else "") + excerpt + if (end < field.length) "…" else "")
    }
    return null
}
