import AlulaProtocol
import Testing

@testable import AlulaSync

struct ConversationTests {
    private func update(_ json: String) throws -> EntriesUpdate {
        decodeEntries(try parseJson([UInt8](json.utf8)))
    }

    private let current: Conversation

    init() throws {
        let data = try parseJson([UInt8](#"{"gen":"g","rev":10,"reset":true,"entries":[{"id":"e","at":0,"rev":10,"text":"current"}]}"#.utf8))
        current = try #require(applyOpened(nil, decodeEntries(data)))
    }

    @Test func authoritativeResetRepairsACursorAheadOfTheComputer() throws {
        let packet = try update(#"{"gen":"g","rev":2,"reset":true,"entries":[{"id":"e","at":0,"rev":2,"text":"fixed"}]}"#)
        let fixed = try #require(applyOpened(current, packet))
        #expect(fixed.rev == 2 && fixed.entries.first?.text == "fixed")
    }

    @Test func rejectsAnOpenReplyWithNoGeneration() throws {
        let packet = try update(#"{"rev":11,"reset":true,"entries":[]}"#)
        #expect(applyOpened(current, packet) == nil)
    }

    @Test func rejectsARewindingDelta() throws {
        let packet = try update(#"{"gen":"g","rev":7,"reset":false,"entries":[]}"#)
        #expect(applyOpened(current, packet) == nil)
    }

    @Test func rejectsAnEntryAheadOfTheCursor() throws {
        let packet = try update(#"{"gen":"g","rev":11,"entries":[{"id":"e","at":0,"rev":12,"text":"bad"}]}"#)
        #expect(applyUpdate(current, packet) == nil)
    }

    @Test func rejectsAnInvalidAppendWithoutMergingOtherEntries() throws {
        let packet = try update(#"{"gen":"g","rev":11,"entries":[{"id":"x","at":1,"rev":11}],"append":[{"id":"e","base":10,"rev":12,"text":"bad"}]}"#)
        #expect(applyUpdate(current, packet) == nil)
    }

    @Test func aNewGenerationCanStartAtZero() throws {
        let packet = try update(#"{"gen":"new","rev":0,"reset":true,"entries":[]}"#)
        #expect(applyUpdate(current, packet) == Conversation(gen: "new", rev: 0, more: false, entries: []))
    }
}
