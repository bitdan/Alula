import AlulaProtocol
import AlulaTestSupport
import Testing

@testable import AlulaMarkdown

struct MarkdownTests {
    private let cases: [[String: JSONValue]]

    init() throws {
        cases = JSONValue?(try readBehavior("markdown")).list.map { JSONValue?($0).fields }
    }

    @Test func readsEveryCase() {
        #expect(cases.count > 20)
        for one in cases {
            let blocks = parseMarkdown(one["text"].text)
            #expect(describe(blocks) == one["blocks"], "\(one["name"].text)")
            if let plain = one["plain"].textOrNil { #expect(plainText(blocks) == plain, "\(one["name"].text)") }
        }
    }

    @Test(arguments: ["\n\n", "\n\n\n# 标题\n\n"])
    func streamsWithoutTouchingFinishedParts(_ separator: String) {
        let texts = cases.map { $0["text"].text }.filter { !$0.contains("没写完") && !$0.unicodeScalars.contains("\r") }
        let text = Array((texts.joined(separator: separator) + "\n").unicodeScalars)
        var streaming = StreamingMarkdown()
        var previous: [Part] = []
        for end in 0...text.count {
            let parts = streaming.update(string(text[..<end]))
            #expect(zip(previous.dropLast(), parts).allSatisfy { $0 === $1 } && parts.map(\.index) == Array(parts.indices))
            previous = parts
        }
        #expect(previous.count > 20)
        #expect(previous.flatMap(\.blocks) == parseMarkdown(string(text[...])))
    }

    @Test func keepsListsAndCodeWhole() {
        func closed(_ text: String) -> Int {
            var streaming = StreamingMarkdown()
            return streaming.update(text).count - 1
        }
        #expect(closed("```\na\n\nbbbbb\n") == 0)
        #expect(closed("- a\n\n- bbbbbbbbbbbbb") == 0)
        #expect(closed("para\n\n1") == 0)
        #expect(closed("para\n\nnext") == 1)
        #expect(closed("para\n\n2024 was a year") == 1)
    }

    @Test func startsOverWhenTheTextWasReplaced() {
        var streaming = StreamingMarkdown()
        _ = streaming.update("one\n\ntwo\n\nthree")
        #expect(streaming.update("else").map { plainText($0.blocks) } == ["else"])
    }

    /// Each of these takes minutes when anything is looked for again and again.
    @Test(.timeLimit(.minutes(1)), arguments: [
        "*", "**a ", "_a", "[", "[a](", "`", "`a``", "<", "> ", "- ", "|", "~~a", "&", "http://", "1. ", "\\", "(", "a\n\n- ",
    ])
    func isQuickWithStrangeInput(_ mark: String) {
        _ = parseMarkdown(String(repeating: mark, count: 64 * 1024 / mark.count))
    }

    private func describe(_ blocks: [Block]) -> JSONValue {
        .array(blocks.map(describe))
    }

    private func describe(_ block: Block) -> JSONValue {
        switch block {
        case .paragraph(let text): return describe(text)
        case .heading(let level, let text): return .object(["heading": .number(Double(level)), "text": describe(text)])
        case .code(let language, let text): return .object(["code": .string(text), "language": .string(language)])
        case .quote(let blocks): return .object(["quote": describe(blocks)])
        case .items(let start, let items):
            var fields: [String: JSONValue] = ["items": .array(items.map { describe($0.blocks) })]
            if let start { fields["start"] = .number(Double(start)) }
            if items.contains(where: { $0.isDone != nil }) {
                fields["done"] = .array(items.map { $0.isDone.map(JSONValue.bool) ?? .null })
            }
            return .object(fields)
        case .table(let rows): return .object(["table": .array(rows.map { .array($0.map(describe)) })])
        case .rule: return .string("rule")
        }
    }

    private func describe(_ spans: [Span]) -> JSONValue {
        .array(spans.map { span in
            var styles: [String] = []
            if span.isBold { styles.append("bold") }
            if span.isItalic { styles.append("italic") }
            if span.isStruck { styles.append("struck") }
            if span.isCode { styles.append("code") }
            if let link = span.link { styles.append("link=\(link)") }
            return styles.isEmpty ? .string(span.text) : .object([span.text: .string(styles.joined(separator: " "))])
        })
    }
}
