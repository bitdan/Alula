package io.github.bitdan.alula.ui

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
