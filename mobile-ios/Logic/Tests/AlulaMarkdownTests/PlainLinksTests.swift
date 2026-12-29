import Testing
@testable import AlulaMarkdown

@Test func preservesLiteralTextAndFindsMultipleAddresses() {
    let text = "看（https://example.com/a_(b)），再看 HTTP://localhost:8080/a?b=1#c. **原文**"
    let spans = plainLinkSpans(text)
    #expect(spans.map(\.text).joined() == text)
    #expect(spans.compactMap(\.link) == ["https://example.com/a_(b)", "HTTP://localhost:8080/a?b=1#c"])
}

@Test func ignoresOtherSchemesCredentialsAndEmptyHosts() {
    let text = "file:///x data:text javascript:https://x ftp://a myhttps://x http:///x https://user@host"
    #expect(plainLinkSpans(text) == [Span(text: text)])
}
