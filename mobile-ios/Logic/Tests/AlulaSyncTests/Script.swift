import AlulaConnection
import AlulaNotify
import AlulaProtocol
import AlulaTestSupport
import Foundation

@testable import AlulaSync

struct Mismatch: Error, CustomStringConvertible {
    let description: String

    init(_ description: String) {
        self.description = description
    }
}

private func check(_ isTrue: Bool, _ problem: @autoclosure () -> String) throws(Mismatch) {
    if !isTrue { throw Mismatch(problem()) }
}

private func list(of ids: [String]) -> JSONValue {
    .array(ids.map(JSONValue.string))
}

func questionAnswer(_ value: JSONValue?) -> QuestionAnswer {
    QuestionAnswer(options: value.fields["options"].list.map { Int(JSONValue?($0).count) }, text: value.fields["text"].text)
}

/// One run of the app.
@LogicActor
private func newApp(_ world: World, _ storage: MemoryStorage, _ notices: Notices) -> (AppTools, PairedComputers, Notifier) {
    let tools = AppTools(world)
    let app = PairedComputers(storage: storage, tools: tools, platform: .ios, appVersion: "test")
    let notifier = Notifier(paired: app, sink: notices)
    notices.shown = []
    app.watcher = notifier
    return (tools, app, notifier)
}

/// The notifications of the system.
@LogicActor
private final class Notices: NoticeSink {
    var shown: [SessionNotice] = []
    /// How often the user was called.
    var told = 0

    func show(_ notice: SessionNotice) {
        shown.append(notice)
        told += 1
    }

    func withdraw(_ place: SessionPlace) {
        shown.removeAll { $0.place == place }
    }

    func show(_ notice: ReceivedNotice) {}

    func withdrawReceived(_ computer: String) {}
}

/// Plays one script of protocol/behavior, see the README there.
@LogicActor
final class Script {
    private struct Request {
        let from: Connection
        let id: String
        let op: String
        let args: JSONValue?
    }

    private let name: String
    private let setup: [JSONValue]
    private let steps: [JSONValue]

    private let world = World()
    private let storage = MemoryStorage()
    private var tools: AppTools
    private var app: PairedComputers
    private let notices = Notices()
    private var notifier: Notifier
    private var pairing: (any Cancellable)?
    private var ignoresPings = false
    private var requests: [Request] = []
    private var pings: [JSONValue] = []
    private var names: [String: String] = [:]
    private var results: [String: JSONValue] = [:]
    private var outputs: [String: TaskOutput] = [:]

    private let secret = toBase64Url([UInt8](repeating: 0, count: 16))
    private var computerId: String { toBase64Url(world.computerKeys.publicKey) }

    init(_ script: JSONValue) throws {
        let script = JSONValue?(script).fields
        name = script["name"].text
        steps = script["steps"].list
        setup = try script["after"].textOrNil.map { JSONValue?(try readBehavior("setups")).fields[$0].list } ?? []
        (tools, app, notifier) = newApp(world, storage, notices)
        try app.load()
    }

    func run() throws {
        world.onRequest = { [unowned self] from, message in
            let request = JSONValue?(message).fields
            if request["op"].text == "ping" {
                pings.append(request["args"] ?? .null)
                if !ignoresPings { try? from.send(answer(to: request["id"].text, ["ok": .bool(true)])) }
            } else {
                requests.append(Request(from: from, id: request["id"].text, op: request["op"].text, args: request["args"]))
            }
        }
        for (number, value) in (setup + steps).enumerated() {
            do {
                try play(JSONValue?(value).fields)
                world.pass()
            } catch {
                let step = String(decoding: writeJson(value), as: UTF8.self)
                throw Mismatch("\(name)\nstep \(number + 1 - setup.count): \(step)\n\(error)")
            }
        }
    }

    private func play(_ step: [String: JSONValue]) throws {
        if let action = step["app"].textOrNil {
            try act(action, step)
        } else if let address = step["host"].textOrNil {
            guard let state = HostState(rawValue: step["is"].text) else { throw Mismatch("Unknown state") }
            world.hosts[address] = state
        } else if let time = step["pass"].numberOrNil {
            world.pass(time)
        } else if let shift = step["wall_shift"].numberOrNil {
            world.wallShift += shift
        } else if step["cut"] != nil {
            world.connections.forEach { $0.cut() }
        } else if step["ignore_pings"] != nil {
            ignoresPings = step["ignore_pings"].flag
        } else if let messages = step["batch"] {
            try newest().send(named(.object(["t": .string("batch"), "messages": messages])))
        } else if step["event"] != nil {
            try newest().send(named(.object(step.merging(["t": .string("event")]) { old, _ in old })))
        } else if step["hello"] != nil {
            try greet(step["hello"].fields.mapValues(named))
        } else if step["disk_full"] != nil {
            storage.diskFull = step["disk_full"].flag
        } else if step["request"] != nil {
            try takeRequest(step)
        } else if let known = step["answer"].textOrNil {
            guard let outcome = outcome(in: step) else { throw Mismatch("No answer") }
            try newest().send(answer(to: names[known] ?? "", outcome))
        } else if step["no_requests"] != nil {
            try check(requests.isEmpty, "Still there: \(requests.map(\.op))")
        } else if step["different"] != nil {
            let ids = step["different"].list.map { names[JSONValue?($0).text] }
            try check(!ids.contains(nil) && Set(ids).count == ids.count, "The same id")
        } else if step["expect"] != nil {
            for (what, expected) in step["expect"].fields { try compare(what, expected, look(what)) }
        } else {
            throw Mismatch("Unknown step")
        }
    }

    private func newest() throws -> Connection {
        guard let connection = world.connections.last else { throw Mismatch("Not connected") }
        return connection
    }

    private func computer() throws -> Computer {
        guard let paired = app.state.computers.first(where: { $0.id == computerId }) else { throw Mismatch("Not paired") }
        return paired.computer
    }

    private func act(_ action: String, _ step: [String: JSONValue]) throws {
        let session = step["session"].text
        let resultName = step["result"].text
        let report: @LogicActor (ActionResult) -> Void = { [unowned self] in results[resultName] = .string(describe($0)) }
        switch action {
        case "pair":
            let addresses = step["addresses"].list.map { JSONValue?($0).text }.joined(separator: ",")
            let link = try parsePairingLink("alula://pair?v=3&k=\(computerId)&s=\(secret)&a=\(addresses)")
            pairing = app.pair(link, deviceName: "Test") { [unowned self] in results["pair"] = .string(describe($0)) }
        case "cancel_pairing": pairing?.cancel()
        case "restart":
            // The system ends the app without a word, and the user opens it again.
            tools.kill()
            (tools, app, notifier) = newApp(world, storage, notices)
            try app.load()
        case "foreground":
            notifier.setInView(.everything)
            app.setForeground(true)
        case "background":
            if step["kept"].flag { notifier.setInView(.nothing) }
            app.setForeground(false, keepAlive: step["kept"].flag)
        case "look_at":
            notifier.setInView(session.isEmpty ? .everything : .only(SessionPlace(computer: computerId, session: session)))
        case "open_notice": app.openSession(computerId, session)
        case "settings":
            app.changeSettings {
                if step["stays_connected"] != nil { $0.staysConnected = step["stays_connected"].flag }
                if step["notifies_done"] != nil { $0.notifiesDone = step["notifies_done"].flag }
            }
        case "opened": app.sessionOpened()
        case "forget": app.forget(computerId)
        case "network": app.setNetwork(step["on"].flag)
        case "retry": try computer().retryNow()
        case "open": try computer().openSession(session)
        case "close": try computer().closeSession(session)
        case "earlier": try computer().loadEarlier(session)
        case "fetch":
            try computer().fetchEntry(session, step["entry"].text) { [unowned self] entry in
                results[resultName] = (entry?.tool?.detail ?? entry?.text).map(JSONValue.string) ?? .null
            }
        case "draft": try computer().setDraft(session, step["text"].text)
        case "send":
            let text = String(repeating: step["text"].text, count: max(1, Int(step["times"].count)))
            try computer().sendMessage(session, text, step["when"].text == "now" ? .now : .queue)
        case "retry_message", "discard_message":
            let index = step["index"].numberOrNil.map(Int.init)
            let computer = try computer()
            let id = index.map { computer.state.outbox[$0].id } ?? names[step["message"].text] ?? ""
            if action == "retry_message" { computer.retryMessage(id) } else { computer.discardMessage(id) }
        case "stop_turn": try computer().stopTurn(session, onResult: report)
        case "next_queued": try computer().sendNextQueued(session, onResult: report)
        case "seen": try computer().markSeen(session)
        default: try choose(action, step, report)
        }
    }

    private func choose(_ action: String, _ step: [String: JSONValue], _ report: @escaping @LogicActor (ActionResult) -> Void) throws {
        let session = step["session"].text
        let computer = try computer()
        switch action {
        case "answer_card": computer.answerCard(session, step["card"].text, cardAnswer(step["answer"].fields), onResult: report)
        case "mode": computer.setMode(session, step["mode"].text, onResult: report)
        case "model": computer.setModel(session, model: step["model"].textOrNil, effort: step["effort"].textOrNil, onResult: report)
        case "mute": computer.setMuted(session, step["muted"].flag, onResult: report)
        case "model_options": computer.getModelOptions(session, onResult: reportAnswer(step) { list(of: $0.models.map(\.id)) })
        case "start_options": computer.getStartOptions(onResult: reportAnswer(step) { list(of: $0.projects.map(\.path)) })
        case "folders": computer.getFolders(step["path"].textOrNil, onResult: reportAnswer(step) { list(of: $0.folders.map(\.path)) })
        case "issues":
            computer.getIssues(step["project"].text, step["repo"].textOrNil, search: step["search"].text, onResult: reportAnswer(step) { found in
                if let stop = found.stop { return list(of: ["\(found.repo): \(stop.code)"]) }
                return list(of: found.issues.map { "\(found.repo)#\($0.number)" })
            })
        case "issue":
            computer.getIssue(step["project"].text, step["repo"].textOrNil, step["issue"].text, onResult: reportAnswer(step) { .string($0.title) })
        case "start":
            let chat = RemoteOperation.sessionStart(
                project: step["project"].text, agent: step["agent"].text, text: step["text"].text, model: step["model"].textOrNil,
                worktree: step["worktree"].flag,
                issue: step["issue"].map { StartIssue(mark: JSONValue?($0).fields["mark"].text, branch: JSONValue?($0).fields["branch"].text) }
            )
            computer.startSession(chat, onResult: reportAnswer(step) { .string($0) })
        case "fork": computer.forkSession(session, step["entry"].text, onResult: reportAnswer(step) { .string($0) })
        case "fork_all": computer.forkWhole(session, onResult: reportAnswer(step) { .string($0) })
        case "pin": computer.setPinned(session, step["pinned"].flag, onResult: report)
        case "unread": computer.setUnread(session, step["unread"].flag, onResult: report)
        case "rename": computer.renameSession(session, step["name"].text, onResult: report)
        case "archive": computer.archiveSession(session, isWarned: step["warned"].flag, onResult: report)
        case "delete":
            computer.deleteSession(session, forever: step["forever"].flag, isWarned: step["warned"].flag, onResult: report)
        case "archive_preview": computer.previewArchived(step["record"].text, onResult: reportAnswer(step) { list(of: $0.messages.map(\.text)) })
        case "archive_list": computer.getArchive(onResult: reportAnswer(step) { list(of: $0.sessions.map(\.record)) })
        case "restore": computer.restoreArchived(step["record"].text, onResult: reportAnswer(step) { .string($0) })
        case "delete_archived": computer.deleteArchived(step["record"].text, forever: step["forever"].flag, onResult: report)
        case "changes": computer.getChanges(session, onResult: reportAnswer(step) { list(of: $0.files.map(\.path)) })
        case "diff": computer.getDiff(session, step["path"].text, onResult: reportAnswer(step) { .string($0.unseen?.rawValue ?? $0.text) })
        case "file": computer.readFile(session, step["path"].text, onResult: reportAnswer(step) { .string($0.unseen?.rawValue ?? $0.text) })
        case "task_output":
            let name = step["result"].text
            computer.getTaskOutput(session, step["task"].text, known: outputs[step["known"].text]) { [unowned self] answer in
                if case .got(let output) = answer { outputs[name] = output }
                reportAnswer(step) { (output: TaskOutput) in .string(output.output) }(answer)
            }
        case "stop_task": computer.stopTask(session, step["task"].text, onResult: report)
        case "pulls": computer.getPulls(session, onResult: reportAnswer(step) { list(of: $0.pulls.map(\.url)) })
        case "carry": computer.carrySession(session, step["agent"].text, onResult: reportAnswer(step) { .string($0) })
        case "quote": computer.addQuote(session, step["text"].text)
        case "remove_quote": computer.removeQuote(session, Int(step["index"].count))
        case "add_images":
            let prepared = step["sizes"].list.map { PreparedImage(data: image(of: Int(JSONValue?($0).count)), thumbnail: [1], width: 4, height: 3) }
            results[step["result"].text] = .bool(computer.addImages(session, prepared))
            let kept = computer.state.drafts[session]?.images ?? []
            for (index, name) in step["ids"].list.enumerated() { names[JSONValue?(name).text] = kept[index].id }
        case "remove_image": computer.removeImage(session, names[step["image"].text] ?? "")
        case "delete_draft": computer.deleteDraft(session)
        case "send_draft": computer.sendDraft(session, step["text"].text, .queue, forImages: step["for_images"].text)
        default: try finish(action, step, report)
        }
    }

    private func finish(_ action: String, _ step: [String: JSONValue], _ report: @escaping @LogicActor (ActionResult) -> Void) throws {
        let session = step["session"].text
        let mark = step["mark"].text
        let computer = try computer()
        switch action {
        case "prepare_pull": computer.preparePull(session, onResult: reportAnswer(step) { .string($0.branch) })
        case "write_pull": computer.writePull(session, mark: mark, onResult: reportAnswer(step) { .string($0.title) })
        case "create_pull":
            let order = PullOrder(
                mark: mark, title: step["title"].text, body: step["body"].text, base: step["base"].text, isDraft: step["draft"].flag
            )
            computer.createPull(session, order, onResult: reportAnswer(step) { .string($0.url) })
        case "pull_checks":
            computer.getPullDetail(session, url: step["url"].text, onResult: reportAnswer(step) { detail in
                list(of: detail.checks.map { "\($0.name): \($0.state.rawValue)" })
            })
        case "prepare_hand":
            guard let what = HandOverKind(rawValue: step["what"].text) else { throw Mismatch("Unknown: \(step)") }
            computer.prepareHandOver(session, mark: mark, what, onResult: reportAnswer(step) { .string($0.text) })
        case "send_hand": computer.sendHandOver(session, step["hand"].text, onResult: report)
        case "revert": computer.revertSession(session, step["entry"].text, onResult: report)
        case "check_tree": computer.checkTree(session, onResult: reportAnswer(step) { $0.branch.map(JSONValue.string) ?? .null })
        case "remove_tree":
            computer.removeTree(session, mark: mark, deletesBranch: step["delete_branch"].flag, onResult: report)
        default: throw Mismatch("Unknown action")
        }
    }

    private func reportAnswer<Value>(
        _ step: [String: JSONValue], _ write: @escaping @LogicActor (Value) -> JSONValue
    ) -> @LogicActor (Answer<Value>) -> Void {
        let name = step["result"].text
        return { [unowned self] answer in
            switch answer {
            case .got(let value): results[name] = write(value)
            case .failed(let result): results[name] = .string(describe(result))
            }
        }
    }

    private func cardAnswer(_ answer: [String: JSONValue]) -> CardAnswer {
        if answer["skip"] != nil { return .skip }
        if answer["answers"] != nil { return .answer(answer["answers"].list.map { questionAnswer($0) }) }
        return .decide(Decision(rawValue: answer["decision"].text) ?? .cancel, feedback: answer["feedback"].textOrNil)
    }

    private func greet(_ changes: [String: JSONValue]) throws {
        let request = try next("hello")
        let usual: [String: JSONValue] = [
            "capabilities": .object(["eventBatch": .number(32)]),
            "protocol": .number(3), "epoch": .string("one"), "access": .string("operate"), "computer": .object(["name": .string("PC")]),
            "sessions": .array([]),
        ]
        let data = usual.merging(changes) { _, changed in changed }
        try request.from.send(answer(to: request.id, ["ok": .bool(true), "data": .object(data)]))
    }

    private func takeRequest(_ step: [String: JSONValue]) throws {
        let request = try next(step["request"].text)
        if let args = step["args"] {
            // The one thing the two apps say differently.
            var expected = JSONValue?(args).fields
            if expected["platform"] != nil { expected["platform"] = .string("ios") }
            try compare("args", .object(expected), request.args ?? .null)
        }
        if let name = step["id"].textOrNil {
            try check(names[name, default: request.id] == request.id, "Another id: \(request.id)")
            names[name] = request.id
        }
        if request.op == "image.put" { try checkChunk(request.args.fields) }
        if let outcome = outcome(in: step) { try request.from.send(answer(to: request.id, outcome)) }
    }

    private func outcome(in step: [String: JSONValue]) -> [String: JSONValue]? {
        if let data = step["data"] { return ["ok": .bool(true), "data": data] }
        return step["error"].map { ["ok": .bool(false), "error": $0] }
    }

    private func image(of size: Int) -> [UInt8] {
        (0..<size).map { UInt8($0 % 251) }
    }

    private func checkChunk(_ args: [String: JSONValue]) throws {
        let at = Int(args["at"].count)
        let size = Int(args["size"].count)
        let expected = Data(image(of: size)[at..<min(at + 30 * 1024, size)])
        try check(Data(base64Encoded: args["data"].text) == expected, "Another piece of the picture")
    }

    private func next(_ op: String) throws -> Request {
        guard let request = requests.first else { throw Mismatch("No request") }
        requests.removeFirst()
        try check(request.op == op, "The request is \(request.op)")
        return request
    }

    private func answer(to id: String, _ outcome: [String: JSONValue]) -> JSONValue {
        .object(outcome.merging(["t": .string("res"), "id": .string(id)]) { old, _ in old })
    }

    /// With the ids that the names stand for.
    private func named(_ value: JSONValue) -> JSONValue {
        switch value {
        case .object(let fields): .object(fields.mapValues(named))
        case .array(let items): .array(items.map(named))
        case .string(let text): .string(names[text] ?? text)
        default: value
        }
    }

    // MARK: What the user would see

    private func look(_ what: String) throws -> JSONValue {
        switch what {
        case "computers": return .array(app.state.computers.map { .string($0.computer.state.name) })
        case "addresses": return list(of: app.state.computers.first { $0.id == computerId }?.addresses ?? [])
        case "removed_by": return app.state.removedBy.map(JSONValue.string) ?? .null
        case "files": return .number(Double(storage.stores[computerId]?.keys.count { !$0.hasPrefix("picture") } ?? 0))
        case "attempts": return .number(Double(world.opened.count))
        case "connections": return .number(Double(world.connections.count))
        case "pings":
            defer { pings = [] }
            return .array(pings)
        case "results": return .object(results)
        case "notices": return .array(notices.shown.map(describe))
        case "told":
            defer { notices.told = 0 }
            return .number(Double(notices.told))
        case "selected": return app.state.selected.flatMap { app.state.lastSessions[$0.id] }.map(JSONValue.string) ?? .null
        case "opening": return .bool(app.state.isOpening)
        case "settings":
            let settings = app.state.settings
            return .object(["stays_connected": .bool(settings.staysConnected), "notifies_done": .bool(settings.notifiesDone)])
        default: return try look(what, try computer().state)
        }
    }

    private func look(_ what: String, _ state: ComputerState) throws -> JSONValue {
        switch what {
        case "status": .string(state.status.rawValue)
        case "in_use": state.address.map(JSONValue.string) ?? .null
        case "name": .string(state.name)
        case "access": .string(state.access.rawValue)
        case "present": .bool(state.isPresent)
        case "busy": .bool(isBusy(state))
        case "drafts": encodeDrafts(state.drafts)
        case "outbox": encodeOutbox(state.outbox)
        case "limits": state.imageLimits.map { .number(Double($0.count)) } ?? .null
        case "archive": .bool(state.canSeeArchive)
        case "sees_files": .bool(state.canSeeFiles)
        case "can_finish": .bool(state.canFinish)
        case "sees_progress": .bool(state.canSeeProgress)
        case "progress": .object(state.conversations.mapValues { view in view.progress.map { describe($0) } ?? .null })
        case "upload": state.upload.map { .object(["message": .string($0.message), "progress": .number($0.progress), "image": .number(Double($0.image)), "fraction": .number($0.fraction)]) } ?? .null
        case "answered": list(of: state.answeredCards.sorted())
        case "sessions": JSONValue?(encodeComputer(epoch: "", state)).fields["sessions"] ?? .null
        case "views": .object(state.conversations.mapValues { .string($0.state.rawValue) })
        case "entries": .object(state.conversations.mapValues { .array($0.conversation?.entries.map { .string($0.text) } ?? []) })
        case "more": .object(state.conversations.mapValues { $0.conversation.map { .bool($0.more) } ?? .null })
        default: throw Mismatch("Unknown: \(what)")
        }
    }

    /// Objects may have more than what is expected, lists may not.
    private func compare(_ place: String, _ expected: JSONValue, _ actual: JSONValue) throws {
        switch (expected, actual) {
        case (.object(let expected), .object(let actual)):
            for (key, value) in expected { try compare("\(place).\(key)", value, actual[key] ?? .null) }
        case (.array(let expected), .array(let actual)) where expected.count == actual.count:
            for (index, pair) in zip(expected, actual).enumerated() { try compare("\(place)[\(index)]", pair.0, pair.1) }
        default:
            let known = named(expected)
            try check(known == actual, "\(place) should be \(known) but is \(actual)")
        }
    }

    private func describe(_ progress: SessionProgress) -> JSONValue {
        .object([
            "plan": list(of: progress.plan.map(\.state.rawValue)),
            "agents": list(of: progress.agents.map(\.state.rawValue)),
            "tasks": list(of: progress.tasks.map(\.id)),
        ])
    }

    private func describe(_ notice: SessionNotice) -> JSONValue {
        let card = notice.card.map { card in
            switch card {
            case .command: "command"
            case .files: "files"
            case .permissions: "permissions"
            case .tool: "tool"
            case .delegation: "delegation"
            case .setup: "setup"
            case .plan: "plan"
            case .questions: "questions"
            case .computer: "computer"
            }
        }
        return .object([
            "session": .string(notice.place.session), "kind": .string(notice.kind.rawValue), "agent": .string(notice.agent),
            "title": .string(notice.title), "card": card.map(JSONValue.string) ?? .null,
        ])
    }

    private func describe(_ result: ActionResult) -> String {
        switch result {
        case .done: "done"
        case .offline: "offline"
        case .lost: "lost"
        case .refused(let code): code.rawValue
        case .stopped(let stop): stop.code
        }
    }

    private func describe(_ result: PairResult) -> String {
        switch result {
        case .paired(let access, _): access.rawValue
        case .refused(let code): code.rawValue
        case .unreachable: "unreachable"
        }
    }
}
