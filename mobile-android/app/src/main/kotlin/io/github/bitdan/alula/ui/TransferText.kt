package io.github.bitdan.alula.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.Text
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withLink
import io.github.bitdan.alula.markdown.plainLinkSpans

@Composable
internal fun transferText(content: String): AnnotatedString {
    val accent = palette.accent
    return remember(content, accent) {
        val style = TextLinkStyles(SpanStyle(color = accent, textDecoration = TextDecoration.Underline))
        buildAnnotatedString {
            for (span in plainLinkSpans(content)) {
                val link = span.link
                if (link == null) append(span.text)
                else withLink(LinkAnnotation.Url(link, style)) { append(span.text) }
            }
        }
    }
}

// Only describe the URL locally. Rendering a message must never contact the site.
@Composable
internal fun LinkCard(content: String) {
    val card = remember(content) {
        plainLinkSpans(content).firstNotNullOfOrNull { span ->
            val link = span.link ?: return@firstNotNullOfOrNull null
            val uri = try { java.net.URI(link) } catch (_: java.net.URISyntaxException) { return@firstNotNullOfOrNull null }
            if (uri.scheme?.lowercase() !in setOf("http", "https") || uri.rawUserInfo != null || uri.host.isNullOrBlank()) {
                return@firstNotNullOfOrNull null
            }
            buildAnnotatedString {
                withLink(LinkAnnotation.Url(link)) {
                    append(uri.rawAuthority)
                    uri.rawPath?.takeIf { it.isNotEmpty() && it != "/" }?.let { append("\n"); append(it) }
                }
            }
        }
    } ?: return
    Text(card, Modifier.padding(top = 6.dp).background(palette.surface, RoundedCornerShape(8.dp)).padding(10.dp),
        color = palette.accent, maxLines = 2, overflow = TextOverflow.Ellipsis)
}
