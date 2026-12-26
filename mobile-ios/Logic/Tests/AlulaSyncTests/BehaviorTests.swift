import AlulaConnection
import AlulaProtocol
import AlulaTestSupport
import Testing

@testable import AlulaSync

/// The rules in protocol/behavior, step by step. The Android app is tested against the same files.
struct BehaviorTests {
    struct Case: Sendable, CustomTestStringConvertible {
        let script: JSONValue

        var testDescription: String { JSONValue?(script).fields["name"].text }
    }

    static func cases(_ file: String) -> [Case] {
        // A file that cannot be read has no cases, which the count below notices.
        (try? readBehavior(file)).list.map(Case.init)
    }

    @Test(arguments: ["connection", "messages", "sessions", "actions", "finish", "images", "notices"])
    func hasCases(_ file: String) {
        #expect(Self.cases(file).count > 10)
    }

    @Test(arguments: ["connection", "messages", "sessions", "actions", "finish", "images", "notices"].flatMap(cases))
    @LogicActor
    func behaves(_ one: Case) throws {
        try Script(one.script).run()
    }
}
