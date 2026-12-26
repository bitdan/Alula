@testable import AlulaProtocol
import AlulaTestSupport
import Testing

@testable import AlulaSync

/// The pure rules in protocol/behavior/files.json.
struct FilesTests {
    private let cases: [String: JSONValue]

    init() throws {
        cases = JSONValue?(try readBehavior("files")).fields
    }

    private func cases(of name: String) -> [[JSONValue?]] {
        cases[name].list.map { JSONValue?($0).list.map { $0 } }
    }

    @Test func findsFiles() {
        for (name, find) in [("links", fileLink), ("code", fileInCode)] {
            for one in cases(of: name) {
                let expected = one[1].textOrNil.map { FileLink(path: $0, line: one[2].numberOrNil.map(Int.init)) }
                #expect(find(one[0].text) == expected, "\(name) \(one[0].text)")
            }
        }
    }

    @Test func numbersLines() {
        for item in cases["lines"].list {
            let one = JSONValue?(item).fields
            let expected = one["lines"].list.map { JSONValue?($0).list.map { JSONValue?($0) } }
                .map { TextLine(number: $0[0].numberOrNil.map(Int.init), text: $0[1].text) }
            #expect(textLines(one["text"].text, limit: Int(one["limit"].count)) == expected)
        }
        // Never in the middle of a character.
        #expect(textLines("a\u{1F600}b", limit: 2).map(\.text) == ["a\u{1F600}", "b"])
        #expect(textLines(String(repeating: "x", count: 5000)).allSatisfy { $0.text.count <= 1000 })
    }

    @Test func readsDiffs() {
        for one in cases(of: "marks") { #expect(diffMark(one[0].text).rawValue == one[1].text, "\(one[0].text)") }
    }
}
