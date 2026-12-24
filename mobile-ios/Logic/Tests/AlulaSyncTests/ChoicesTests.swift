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

    @Test func choosesFirst() throws {
        var options = decodeStartOptions(cases["start_options"])
        for item in cases["first"].list {
            let one = JSONValue?(item).fields
            let start = one["start"].fields
            let project = start["project"].map { Project(path: JSONValue?($0).fields["path"].text, name: JSONValue?($0).fields["name"].text) }
            let from = NewChatStart(project: project, folder: start["folder"].textOrNil, agent: start["agent"].textOrNil)
            let choice = try #require(firstChoice(options, from, access: decodeAccess(one["access"])))
            let actual = [
                "project": choice.project?.path, "agent": choice.agent, "model": choice.model, "effort": choice.effort, "mode": choice.mode,
            ]
            for (what, expected) in one["choice"].fields { #expect(actual[what] == .some(JSONValue?(expected).textOrNil), "\(what)") }
        }
        options.agents = []
        #expect(firstChoice(options, NewChatStart(), access: .operate) == nil)
    }

    @Test func keepsTheEffortIfItCan() {
        let options = decodeStartOptions(cases["start_options"])
        let choice = NewChat(project: nil, agent: "claude", model: "opus", effort: "high", mode: nil)
        for one in cases(of: "models") { #expect(choice.withModel(one[0].text, options).effort == one[1].textOrNil) }
    }
}
