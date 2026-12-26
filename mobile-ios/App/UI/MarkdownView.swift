import AlulaMarkdown
import AlulaSync
import SwiftUI

struct MarkdownView: View {
    let blocks: [Block]
    var depth = 0

    var body: some View {
        VStack(alignment: .leading, spacing: depth == 0 ? 12 : 4) {
            ForEach(blocks.indices, id: \.self) { BlockView(block: blocks[$0], depth: depth) }
        }
    }
}

private struct BlockView: View {
    let block: Block
    let depth: Int
    @Environment(\.openFile) private var openFile

    var body: some View {
        switch block {
        case .paragraph(let spans):
            Text(styled(spans, linksFiles: openFile != nil)).lineSpacing(4)
        case .heading(let level, let spans):
            Text(styled(spans, linksFiles: openFile != nil))
                .font(level == 1 ? .title2.bold() : level == 2 ? .title3.bold() : .headline)
                .padding(.top, 4)
                .accessibilityAddTraits(.isHeader)
        case .code(let language, let text):
            CodeView(text: text, title: language)
        case .quote(let blocks):
            // Not the same type inside itself, which the compiler cannot describe.
            AnyView(MarkdownView(blocks: blocks, depth: depth + 1))
                .padding(.leading, 12)
                .overlay(alignment: .leading) { Color.appBorder.frame(width: 3) }
        case .items(let start, let items):
            VStack(alignment: .leading, spacing: 4) {
                ForEach(items.indices, id: \.self) { index in
                    HStack(alignment: .firstTextBaseline, spacing: 6) {
                        Text(mark(of: items[index], start: start, index: index, depth: depth))
                            .foregroundStyle(Color.appMuted)
                            .frame(minWidth: 16, alignment: .leading)
                        AnyView(MarkdownView(blocks: items[index].blocks, depth: depth + 1))
                    }
                }
            }
        case .table(let rows):
            TableView(rows: rows)
        case .rule:
            Divider().padding(.vertical, 4)
        }
    }
}

private func styled(_ spans: [Span], linksFiles: Bool) -> AttributedString {
    spans.reduce(into: AttributedString()) { whole, span in
        var part = AttributedString(span.text)
        var intent: InlinePresentationIntent = []
        if span.isBold { intent.insert(.stronglyEmphasized) }
        if span.isItalic { intent.insert(.emphasized) }
        if span.isStruck { intent.insert(.strikethrough) }
        if span.isCode {
            intent.insert(.code)
            part.backgroundColor = .appCode
        }
        if !intent.isEmpty { part.inlinePresentationIntent = intent }
        if let url = target(of: span, linksFiles: linksFiles) {
            part.link = url
            part.foregroundColor = .appAccent
            part.underlineStyle = .single
        }
        whole.append(part)
    }
}

/// Agents also link to files of the project, or only name them.
private func target(of span: Span, linksFiles: Bool) -> URL? {
    if let link = span.link, link.hasPrefix("https://") || link.hasPrefix("http://") { return URL(string: link) }
    if !linksFiles { return nil }
    return (span.link.map(fileLink) ?? (span.isCode ? fileInCode(span.text) : nil)).flatMap(address(of:))
}

/// Long lines are not wrapped: code is read by its shape.
struct CodeView: View {
    let text: String
    let title: String
    var canCopy = true

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(title).font(.caption).foregroundStyle(Color.appMuted).lineLimit(1)
                Spacer()
                if canCopy {
                    Button("copy", systemImage: "square.on.square") { UIPasteboard.general.string = text }
                        .labelStyle(.iconOnly)
                        .font(.footnote)
                        .frame(width: 44, height: 40)
                        .foregroundStyle(Color.appMuted)
                }
            }
            .padding(.leading, 12)
            .frame(minHeight: 32)
            ScrollView(.horizontal) {
                Text(text).font(.footnote.monospaced()).lineSpacing(3).fixedSize().padding([.horizontal, .bottom], 12)
            }
            .scrollIndicators(.hidden)
        }
        .background(Color.appCode, in: .rect(cornerRadius: 10))
    }
}

/// As wide as its content needs, and scrolled sideways when that is wider than the screen.
private struct TableView: View {
    let rows: [[[Span]]]
    @Environment(\.openFile) private var openFile

    var body: some View {
        ScrollView(.horizontal) {
            Grid(alignment: .topLeading, horizontalSpacing: 0, verticalSpacing: 0) {
                ForEach(rows.indices, id: \.self) { row in
                    if row > 0 { Divider().gridCellUnsizedAxes(.horizontal) }
                    GridRow {
                        ForEach(rows[row].indices, id: \.self) { column in
                            AtMost(width: 260) { Text(styled(rows[row][column], linksFiles: openFile != nil)) }
                                .font(.subheadline.weight(row == 0 ? .semibold : .regular))
                                .padding(.horizontal, 10)
                                .padding(.vertical, 6)
                        }
                    }
                }
            }
        }
        .scrollIndicators(.hidden)
    }
}

/// As wide as its content likes to be, up to a limit. A frame would not wrap text in something that scrolls sideways.
private struct AtMost: Layout {
    let width: CGFloat

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        guard let content = subviews.first else { return .zero }
        let ideal = content.sizeThatFits(.unspecified)
        return ideal.width <= width ? ideal : content.sizeThatFits(ProposedViewSize(width: width, height: nil))
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        subviews.first?.place(at: bounds.origin, proposal: ProposedViewSize(bounds.size))
    }
}
