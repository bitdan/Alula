package io.github.bitdan.alula.markdown

import org.junit.Assert.assertEquals
import org.junit.Test

class PlainLinksTest {
    @Test fun preservesLiteralTextAndFindsMultipleAddresses() {
        val text = "看（https://example.com/a_(b)），再看 HTTP://localhost:8080/a?b=1#c. **原文**"
        val spans = plainLinkSpans(text)
        assertEquals(text, spans.joinToString("") { it.text })
        assertEquals(listOf("https://example.com/a_(b)", "http://localhost:8080/a?b=1#c"), spans.mapNotNull { it.link })
    }

    @Test fun ignoresOtherSchemesCredentialsAndEmptyHosts() {
        val text = "file:///x data:text javascript:https://x ftp://a myhttps://x http:///x https://user@host"
        assertEquals(listOf(Span(text)), plainLinkSpans(text))
    }
}
