import AlulaMarkdown
import SwiftUI

struct TransferText: View {
    let content: String
    let copy: () -> Void

    var body: some View {
        let spans = plainLinkSpans(content)
        if spans.contains(where: { $0.link != nil }) {
            VStack(alignment: .leading, spacing: 6) {
                Text(attributed(spans)).multilineTextAlignment(.leading)
                if let url = spans.lazy.compactMap({ $0.link.flatMap { URL(string: $0) } }).first(where: {
                    ["http", "https"].contains($0.scheme?.lowercased() ?? "") && $0.user == nil && $0.password == nil && $0.host?.isEmpty == false
                }), let host = url.host {
                    Link(destination: url) {
                        VStack(alignment: .leading, spacing: 3) {
                            Text(verbatim: host + (url.port.map { ":" + String($0) } ?? "")).fontWeight(.semibold)
                            if !url.path.isEmpty && url.path != "/" {
                                Text(verbatim: url.path(percentEncoded: true)).font(.caption)
                            }
                        }.lineLimit(1).padding(10).background(Color.appBackground, in: .rect(cornerRadius: 8))
                    }
                }
            }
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
