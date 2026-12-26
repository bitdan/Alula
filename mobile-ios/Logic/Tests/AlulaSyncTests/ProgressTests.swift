@testable import AlulaProtocol
import AlulaTestSupport
import Testing

@testable import AlulaSync

/// The pure rules in protocol/behavior/progress.json.
struct ProgressTests {
    private let cases: [String: JSONValue]

    init() throws {
        cases = JSONValue?(try readBehavior("progress")).fields
    }

    private func part(_ value: JSONValue?) -> PartOf? {
        let numbers = value.list.map { Int(JSONValue?($0).count) }
        return numbers.count == 2 ? PartOf(part: numbers[0], all: numbers[1]) : nil
    }

    @Test func opensOnlyPullRequests() {
        for item in cases["pages"].list {
            let one: [JSONValue?] = JSONValue?(item).list.map { $0 }
            #expect(isPullPage(one[0].text) == one[1].flag, "\(one[0].text)")
        }
    }

    @Test func countsWhatThereIs() {
        for item in cases["strips"].list {
            let one = JSONValue?(item).fields
            let expected = ProgressCounts(plan: part(one["plan"]), agents: part(one["agents"]), tasks: part(one["tasks"]))
            #expect(countProgress(decodeProgress(one["progress"])) == expected, "\(one["name"].text)")
        }
        #expect(countProgress(nil).isEmpty)
    }

    @Test func tellsHowLongItTook() {
        for item in cases["took"].list {
            let one = JSONValue?(item).fields
            #expect(secondsOf(since: one["since"].count, took: one["took"].numberOrNil, now: one["now"].count) == one["seconds"].count)
        }
    }
}
