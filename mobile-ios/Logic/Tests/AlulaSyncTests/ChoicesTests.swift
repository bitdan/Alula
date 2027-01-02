@testable import AlulaProtocol
import AlulaTestSupport
import Testing

@testable import AlulaSync

/// The pure rules in protocol/behavior/choices.json.
struct ChoicesTests {
    private let cases: [String: JSONValue]

    init() throws {
        cases = JSONValue?(try readBehavior("choices")).fields
    }

    private func cases(of name: String) -> [[JSONValue?]] {
        cases[name].list.map { JSONValue?($0).list.map { $0 } }
    }

    private func question(_ value: JSONValue?) -> Question {
        Question(header: "", question: "", options: [], multi: value.fields["multi"].flag, other: true)
    }

    @Test func answersQuestions() {
        for one in cases(of: "options") {
            #expect(toggleOption(questionAnswer(one[1]), Int(one[2].count), question(one[0])) == questionAnswer(one[3]))
        }
        for one in cases(of: "written") {
            #expect(writeAnswer(questionAnswer(one[1]), one[2].text, question(one[0])) == questionAnswer(one[3]))
        }
        for one in cases(of: "answered") { #expect(questionAnswer(one[0]).isAnswered == one[1].flag) }
    }

    @Test func putsQuotesFirst() {
        for one in cases(of: "messages") {
            #expect(composeMessage(one[0].list.map { JSONValue?($0).text }, one[1].text) == one[2].text)
        }
    }

    @Test func knowsWhatIsAllowed() {
        for one in cases(of: "allowed") {
            #expect(mayUse(PermissionMode(id: "m", name: "M", fullAuto: one[1].flag), access: decodeAccess(one[0])) == one[2].flag)
        }
    }

    @Test func namesFolders() {
        for one in cases(of: "folders") { #expect(folderName(one[0].text) == one[1].text) }
    }

    @Test func restoresAvailableDefaults() throws {
        let options = decodeStartOptions(cases["start_options"])
        var previous = try #require(firstChoice(options, NewChatStart(agent: "claude"), access: .fullAuto))
        previous.model = "haiku"
        let last = ChatDefaults(previous)
        let chat = try #require(firstChoice(options, NewChatStart(), access: .fullAuto, last: last))
        #expect(chat.model == "haiku")
        #expect(chat.effort == nil)
        #expect(chat.mode == "full")
        #expect(firstChoice(options, NewChatStart(), access: .operate, last: last)?.mode == "default")
        #expect(firstChoice(options, NewChatStart(agent: "codex"), access: .fullAuto, last: last)?.agent == "codex")
        previous.model = "gone"
        previous.mode = "default"
        let restored = try #require(firstChoice(options, NewChatStart(), access: .fullAuto, last: ChatDefaults(previous)))
        #expect(restored.model == "opus")
        #expect(restored.effort == "high")
        #expect(restored.mode == "default")
    }

    @Test func choosesFirst() throws {
        var options = decodeStartOptions(cases["start_options"])
        for item in cases["first"].list {
            let one = JSONValue?(item).fields
            let start = one["start"].fields
            let project = start["project"].map { Project(path: JSONValue?($0).fields["path"].text, name: JSONValue?($0).fields["name"].text) }
            let from = NewChatStart(project: project, agent: start["agent"].textOrNil)
            let choice = try #require(firstChoice(options, from, access: decodeAccess(one["access"])))
            let actual = [
                "project": choice.project?.path, "agent": choice.agent, "model": choice.model, "effort": choice.effort, "mode": choice.mode,
            ]
            for (what, expected) in one["choice"].fields { #expect(actual[what] == .some(JSONValue?(expected).textOrNil), "\(what)") }
        }
        options.agents = []
        #expect(firstChoice(options, NewChatStart(), access: .operate) == nil)
    }

    @Test func knowsWhenOneIssueIsMeant() {
        for one in cases(of: "issue_names") { #expect(namesIssue(one[0].text) == one[1].flag, "\(one[0].text)") }
    }

    @Test func reusesOnlyCurrentProjectTrees() throws {
        let project = Project(path: "F:/a", name: "a")
        var session = decodeSession(nil)
        session.project = project
        session.id = "s7"
        session.branch = "feature"
        let tree = LocalSession(key: "stable", session: session)
        let other = Project(path: "F:/b", name: "b")
        var different = tree
        different.session.project = other
        let all = [LocalSession(key: "gone", session: session, isGone: true), different, tree, LocalSession(key: "another", session: session)]
        let options = decodeStartOptions(try parseJson(Array(#"{"reuse":true}"#.utf8)))
        let chat = NewChat(project: project, agent: "codex", reuse: tree)
        #expect(chat.trees(decodeStartOptions(nil), all).isEmpty)
        #expect(chat.trees(options, all) == [tree])
        var busy = LocalSession(key: "busy", session: session)
        busy.session.background = true
        #expect(chat.trees(options, all + [busy]).isEmpty)
        #expect(chat.trees(options, Array(all.reversed())) == [tree])
        var changed = tree
        changed.session.id = "s8"
        #expect(!chat.validPlace([changed]))
        #expect(chat.withProject(other).reuse == nil)
        let operation = try #require(chat.start("go")).with(images: ["picture"])
        let args = JSONValue?(try parseJson(encodeRequest(id: "1", operation))).fields["args"].fields
        #expect(args["reuse"].text == "s7")
        #expect(args["project"].text == project.path)
        #expect(args["worktree"] == nil)
        #expect(args["issue"] == nil)
    }

    @Test func startsFromAnIssue() throws {
        let issue = decodeIssue(try parseJson(Array(#"{"mark":"m","repo":"li/app","number":7,"branch":"agent/issue-7"}"#.utf8)))
        for item in cases["issue_starts"].list {
            let one = JSONValue?(item).fields
            var chat = NewChat(project: Project(path: "F:/a", name: "a"), agent: "claude")
            chat.issue = issue
            chat.branch = one["branch"].text
            if let path = one["project"].textOrNil { chat = chat.withProject(Project(path: path, name: path)) }
            guard case .sessionStart(_, _, let text, _, _, _, let worktree, _, let start, _) = chat.start(one["text"].text) else {
                Issue.record("No start")
                continue
            }
            let expected = one["start"].fields
            #expect(text == expected["text"].text)
            #expect(worktree == expected["worktree"].flag)
            #expect(start?.mark == expected["mark"].textOrNil)
            #expect(start?.branch == expected["branch"].textOrNil)
        }
    }

    @Test func keepsTheEffortIfItCan() {
        let options = decodeStartOptions(cases["start_options"])
        let choice = NewChat(project: nil, agent: "claude", model: "opus", effort: "high", mode: nil)
        for one in cases(of: "models") { #expect(choice.withModel(one[0].text, options).effort == one[1].textOrNil) }
    }
}
