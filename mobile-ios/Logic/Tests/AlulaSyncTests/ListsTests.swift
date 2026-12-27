import AlulaProtocol
import AlulaTestSupport
import Testing

@testable import AlulaSync

/// The pure rules in protocol/behavior/lists.json.
struct ListsTests {
    private let cases: [String: JSONValue]

    init() throws {
        cases = JSONValue?(try readBehavior("lists")).fields
    }

    private func items(_ value: JSONValue?) -> [JSONValue?] {
        value.list.map { $0 }
    }

    @Test func groupsSessions() {
        for value in items(cases["groups"]) {
            let one = value.fields
            let sessions = items(one["sessions"]).map(decodeSession).map { LocalSession(key: $0.id, session: $0) }
            let groups = groupSessions(sessions)
            #expect(groups.pinned.map(\.key) == items(one["pinned"]).map(\.text))
            let expected = items(one["projects"]).map(\.fields)
            let name = one["name"].text
            #expect(groups.projects.map(\.name) == expected.map { $0["name"].text }, "\(name)")
            #expect(groups.projects.map { $0.sessions.map(\.key) } == expected.map { items($0["sessions"]).map(\.text) }, "\(name)")
            #expect(groups.projects.map(\.top.key) == expected.map { $0["top"].text }, "\(name)")
            #expect(groups.projects.map { Int64($0.asking) } == expected.map { $0["asking"].count }, "\(name)")
            #expect(groups.projects.map(\.at) == expected.map { $0["at"].count }, "\(name)")
        }
    }

    @Test func sumsUpWhatHappens() {
        for value in items(cases["overview"]) {
            let one = value.fields
            let overview = Overview(items(one["sessions"]).map(decodeSession).map { LocalSession(key: $0.id, session: $0) })
            let name = one["name"].text
            #expect(overview.waiting.map(\.key) == items(one["waiting"]).map(\.text), "\(name)")
            #expect(overview.running.map(\.key) == items(one["running"]).map(\.text), "\(name)")
            #expect(overview.finished.map(\.key) == items(one["finished"]).map(\.text), "\(name)")
        }
    }

    @Test func saysHowFarASessionIs() {
        for one in items(cases["briefs"]).map({ items($0) }) {
            let line = one[1].fields
            let expected: ChatProgress =
                if one[1].textOrNil != nil {
                    .state
                } else if line["asking"] != nil {
                    .asking(line["asking"].text)
                } else if line["step"] != nil {
                    .step(line["step"].count, of: line["steps"].count, text: line["text"].text)
                } else {
                    .said(line["said"].text)
                }
            #expect(ChatProgress(decodeSession(one[0])) == expected)
        }
    }

    @Test func offersWhatCanBeDone() {
        for value in items(cases["menus"]) {
            let one = value.fields
            let found = actionsFor(decodeSession(one["session"]), access: decodeAccess(one["access"]), isInView: one["in_view"].flag)
            #expect(found.map(\.rawValue) == items(one["actions"]).map(\.text), "\(one["name"].text)")
        }
    }

    @Test func findsSessionsAndNamesModes() {
        for one in items(cases["matches"]).map({ items($0) }) {
            #expect(matches(decodeSession(one[0]), one[1].text) == one[2].flag, "\(one[1].text)")
        }
        for one in items(cases["modes"]).map({ items($0) }) {
            #expect(decodeSession(one[0]).modeName == one[1].textOrNil)
        }
    }

    @Test func ordersRows() {
        for value in items(cases["rows"]) {
            let one = value.fields
            let outgoing = items(one["outgoing"]).map {
                OutgoingMessage(id: $0.text, sessionKey: "s", text: "", delivery: .queue, createdAt: 0)
            }
            let rows = buildRows(items(one["entries"]).map(decodeEntry), outgoing: outgoing, session: decodeSession(one["session"]))
            let written = rows.map { row in
                if case .said(_, isLive: true) = row { "\(row.id) live" } else { row.id }
            }
            #expect(written == items(one["rows"]).map(\.text), "\(one["name"].text)")
        }
    }

    @Test func findsTheAnswersOfATurn() {
        for value in items(cases["answers"]) {
            let one = value.fields
            let entries = items(one["entries"]).map(decodeEntry)
            for (id, expected) in one["answers"].fields {
                let ids = expected == .null ? nil : items(expected).map(\.text)
                #expect(answers(of: id, in: entries)?.map(\.id) == ids, "\(one["name"].text)")
            }
            for scope in [ForkScope.any, .last] {
                #expect(forkable(entries, scope) == Set(items(one[scope.rawValue]).map(\.text)), "\(one["name"].text)")
            }
            #expect(forkable(entries, .nowhere).isEmpty)
        }
    }

    @Test func writesTimesAndCounts() {
        let now: Int64 = 1_798_000_000_000
        for one in items(cases["ago"]).map({ items($0) }) {
            let ago = one[0].count
            let written = switch timeAgo(ago == 0 ? 0 : now - ago, now: now) {
            case .unknown: "unknown"
            case .now: "now"
            case .minutes(let count): "\(count) minutes"
            case .hours(let count): "\(count) hours"
            case .days(let count): "\(count) days"
            case .earlier: "earlier"
            }
            #expect(written == one[1].text)
        }
        for one in items(cases["counts"]).map({ items($0) }) { #expect(formatCount(one[0].count) == one[1].text) }
    }

    @Test func splitsLongTextAtLineEnds() {
        let lines = (0..<500).map { "line \($0)" }.joined(separator: "\n")
        #expect(splitIntoChunks(lines, size: 100).joined(separator: "\n") == lines)
        let oneLine = String(repeating: "x", count: 1000)
        #expect(splitIntoChunks(oneLine, size: 100).joined() == oneLine)
        #expect(splitIntoChunks(oneLine, size: 100).allSatisfy { $0.count <= 100 })
        #expect(splitIntoChunks("").isEmpty)
    }
}
