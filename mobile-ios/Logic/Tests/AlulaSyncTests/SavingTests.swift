import AlulaConnection
import AlulaProtocol
import AlulaTestSupport
import Testing

@testable import AlulaSync

struct SavingTests {
    private let session: Session
    private let entry: Entry

    init() throws {
        session = decodeSession(try parseJson([UInt8](#"""
        {"id": "s7", "record": "claude:3f0c", "title": "修登录", "agent": "claude", "folder": "Winc", "project": {"path": "F:\\Winc", "name": "Winc"},
        "branch": "fix", "state": "running", "since": 5, "touched": 6, "mode": "default", "full_auto": true,
        "modes": [{"id": "default", "name": "默认", "full_auto": true}], "model": "Opus", "effort": "高", "carry": ["codex"], "can": ["steer", "fork_last", "fork_all", "delete"],
        "queue": [{"text": "跑一下", "sent": "x", "cut": 9, "images": 2}], "held": true, "cards": [{"id": "c1", "kind": "plan"}], "muted": true, "pinned": true, "unread": true, "background": true, "pulls": {"count": 2, "state": "open"}}
        """#.utf8)))
        entry = decodeEntry(try parseJson([UInt8](#"""
        {"id": "e1", "at": 1, "rev": 2, "kind": "tool", "text": "", "cut": 3, "sent": "y", "took": 4, "tokens": {"input": 5, "output": 6}, "ended": 8, "revert": true,
        "images": [{"image": "ab", "width": 4, "height": 3, "bytes": 9}, {"width": 1, "height": 2}, {}, {"why": "gone"}],
        "tool": {"title": "t", "result": "r", "state": "failed", "detail": "d", "format": "diff", "cut": 7, "file": "src/a.rs"}}
        """#.utf8)))
    }

    @Test func readsBackWhatItWrote() {
        var state = ComputerState()
        state.name = "PC"
        state.access = .operate
        state.sessions = [LocalSession(key: "k", session: session, isGone: true)]
        let computer = decodeComputer(encodeComputer(epoch: "one", state))
        #expect(computer.epoch == "one" && computer.name == "PC" && computer.access == .operate)
        // Cards may have been answered elsewhere by the time this is read.
        state.sessions[0].session.cards = []
        #expect(computer.sessions == state.sessions)

        let conversation = Conversation(gen: "g", rev: 9, more: true, entries: [entry])
        #expect(decodeConversation(encodeConversation(conversation)) == conversation)

        let failures: [SendFailure?] = [nil, .sessionGone, .tooLong, .refused(.forbidden)]
        let messages = failures.map {
            OutgoingMessage(id: "id", sessionKey: "k", text: "文字", delivery: .now, createdAt: 1, state: .failed, epoch: "one", failure: $0)
        }
        #expect(decodeOutbox(encodeOutbox(messages)) == messages)
        let drafts = ["k": Draft(text: "草稿", quotes: ["引用"], images: [LocalImage(id: "i", size: 3, thumbnail: "AQ==", picture: Picture(id: "ab", width: 4, height: 3, bytes: 3))])]
        #expect(decodeDrafts(encodeDrafts(drafts)) == drafts)
    }

    /// An earlier version did not write down the file of a tool.
    @Test func readsAConversationWithoutTheFileOfATool() throws {
        let conversation = decodeConversation(try parseJson([UInt8](#"""
        {"gen": "g", "rev": 9, "more": true, "entries": [{"id": "e1", "at": 1, "rev": 2, "kind": "tool", "text": "",
        "tool": {"title": "t", "result": "r", "state": "ok", "detail": "d", "format": "diff"}}]}
        """#.utf8)))
        #expect(conversation.gen == "g" && conversation.rev == 9 && conversation.more && conversation.entries.count == 1)
        let tool = try #require(conversation.entries[0].tool)
        #expect(tool.title == "t" && tool.result == "r" && tool.state == .ok && tool.detail == "d" && tool.format == .diff)
        #expect(tool.file == nil)
    }

    @Test @LogicActor func treatsDamagedFilesAsNone() {
        let store = MemoryStorage().open("x")
        store.write("a", [UInt8]("{".utf8))
        #expect(store.readJson("a") == nil)
        #expect(store.readJson("b") == nil)
    }

    @Test func keepsOnlyTheEnd() {
        let entries = (0..<60).map { number in
            var one = entry
            one.id = "e\(number)"
            one.at = Int64(number)
            return one
        }
        let conversation = Conversation(gen: "g", rev: 9, more: false, entries: entries)
        #expect(cacheTail(conversation, budget: 2) == trim(conversation, count: 2))
        #expect(cacheTail(conversation, budget: 0) == trim(conversation, count: 1))
        #expect(validatedCache(conversation) == trim(conversation, count: 50))
        var invalid = conversation
        invalid.entries = [entry, entry]
        #expect(validatedCache(invalid) == nil)
        invalid = conversation
        invalid.rev = 1
        #expect(validatedCache(invalid) == nil)
        let trimmed = trim(conversation, count: 50)
        #expect(trimmed.more && trimmed.entries.count == 50 && trimmed.entries[0].id == "e10")
        #expect(trim(conversation, count: 60) == conversation)
    }

    @Test func resendOnlyWithinKnownLifetime() {
        let message = OutgoingMessage(id: "id", sessionKey: "k", text: "x", delivery: .queue, createdAt: 1000, state: .sent, epoch: "one")
        func state(_ now: Int64) -> SendState { afterReconnect([message], epoch: "one", now: now)[0].state }
        #expect(state(.min) == .unsure)
        #expect(state(1000) == .waiting)
        #expect(state(1000 + 86_399_999) == .waiting)
        #expect(state(1000 + 86_400_000) == .unsure)
    }

    /// The app ended between a greeting and the resend that follows it, and the computer restarted since.
    @Test func doesNotResendWhatLeftBeforeInAnotherRun() {
        let message = OutgoingMessage(id: "id", sessionKey: "k", text: "x", delivery: .queue, createdAt: 0, state: .waiting, epoch: "one")
        #expect(afterReconnect([message], epoch: "one", now: 1)[0].state == .waiting)
        #expect(afterReconnect([message], epoch: "two", now: 1)[0].state == .unsure)
    }
}
