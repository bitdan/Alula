import AlulaMarkdown
import SwiftUI

struct TransferText: View {
    let content: String
    let copy: () -> Void

    var body: some View {
        let spans = plainLinkSpans(content)
        if spans.contains(where: { $0.link != nil }) {
            Text(attributed(spans)).multilineTextAlignment(.leading)
        } else {
            Button(action: copy) { Text(content).multilineTextAlignment(.leading) }
                .buttonStyle(.plain)
                .accessibilityHint("copy")
        }
    }

    private func attributed(_ spans: [AlulaMarkdown.Span]) -> AttributedString {
        var result = AttributedString()
        for span in spans {
            var part = AttributedString(span.text)
            if let link = span.link, let url = URL(string: link) {
                part.link = url
                part.foregroundColor = .appAccent
                part.underlineStyle = .single
            }
            result += part
        }
        return result
    }
}
