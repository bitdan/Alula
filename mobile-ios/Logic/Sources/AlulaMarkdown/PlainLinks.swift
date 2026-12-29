import Foundation

private let webAddress = try! NSRegularExpression(
    pattern: #"(?i)(?<![a-z0-9_+./@:-])https?://[^\s\p{Z}\p{Cc}<>"'\\{}\x60，。！？；：（）【】《》“”‘’、]+"#
)

/// Preserve literal message text, including Markdown marks and punctuation.
public func plainLinkSpans(_ text: String) -> [Span] {
    var spans: [Span] = []
    var offset = text.startIndex
    for match in webAddress.matches(in: text, range: NSRange(text.startIndex..., in: text)) {
        guard let range = Range(match.range, in: text) else { continue }
        var raw = text[range]
        var parens = raw.count { $0 == ")" } - raw.count { $0 == "(" }
        var brackets = raw.count { $0 == "]" } - raw.count { $0 == "[" }
        while let last = raw.last {
            if last == ")", parens > 0 { parens -= 1 }
            else if last == "]", brackets > 0 { brackets -= 1 }
            else if !".,;:!?".contains(last) { break }
            raw.removeLast()
        }
        guard let url = URL(string: String(raw)), let host = url.host, !host.isEmpty,
              url.user == nil, url.password == nil else { continue }
        if offset < range.lowerBound { spans.append(Span(text: String(text[offset..<range.lowerBound]))) }
        spans.append(Span(text: String(raw), link: String(raw)))
        offset = raw.endIndex
    }
    if offset < text.endIndex { spans.append(Span(text: String(text[offset...]))) }
    return spans
}
