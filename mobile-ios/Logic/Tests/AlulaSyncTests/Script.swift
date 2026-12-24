import AlulaConnection
import AlulaProtocol
import AlulaTestSupport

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
    private var pairing: (any Cancellable)?
    private var ignoresPings = false
    private var requests: [Request] = []
    private var pings: [JSONValue] = []
    private var names: [String: String] = [:]
    private var results: [String: JSONValue] = [:]

    private let secret = toBase64Url([UInt8](repeating: 0, count: 16))
    private var computerId: String { toBase64Url(world.computerKeys.publicKey) }

    init(_ script: JSONValue) throws {
        let script = JSONValue?(script).fields
        name = script["name"].text
        steps = script["steps"].list
        setup = try script["after"].textOrNil.map { JSONValue?(try readBehavior("setups")).fields[$0].list } ?? []
        tools = AppTools(world)
        app = PairedComputers(storage: storage, tools: tools, platform: .ios, appVersion: "test")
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
        } else if step["cut"] != nil {
            world.connections.forEach { $0.cut() }
        } else if step["ignore_pings"] != nil {
            ignoresPings = step["ignore_pings"].flag
        } else if step["event"] != nil {
            try newest().send(named(.object(step.merging(["t": .string("event")]) { old, _ in old })))
        } else if step["hello"] != nil {
            try greet(step["hello"].fields)
        } else if step["request"] != nil {
            try takeRequest(step)
        } else if let known = step["answer"].textOrNil {
            try newest().send(answer(to: names[known] ?? "", ["ok": .bool(true), "data": step["data"] ?? .null]))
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
            let link = try parsePairingLink("alula://pair?v=1&k=\(computerId)&s=\(secret)&a=\(addresses)")
            pairing = app.pair(link, deviceName: "Test") { [unowned self] in results["pair"] = .string(describe($0)) }
        case "cancel_pairing": pairing?.cancel()
        case "restart":
            // The system ends the app without a word, and the user opens it again.
            tools.kill()
            tools = AppTools(world)
            app = PairedComputers(storage: storage, tools: tools, platform: .ios, appVersion: "test")
            try app.load()
        case "foreground": app.setForeground(true)
        case "background": app.setForeground(false, keepAlive: step["kept"].flag)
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
        case "retry_message": try computer().retryMessage(names[step["message"].text] ?? "")
        case "discard_message": try computer().discardMessage(names[step["message"].text] ?? "")
        case "stop_turn": try computer().stopTurn(session, onResult: report)
        case "next_queued": try computer().sendNextQueued(session, onResult: report)
        case "seen": try computer().markSeen(session)
        default: throw Mismatch("Unknown action")
        }
    }

    private func greet(_ changes: [String: JSONValue]) throws {
        let request = try next("hello")
        let usual: [String: JSONValue] = [
            "protocol": .number(1), "epoch": .string("one"), "access": .string("operate"), "computer": .object(["name": .string("PC")]),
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
        if let data = step["data"] {
            try request.from.send(answer(to: request.id, ["ok": .bool(true), "data": data]))
        } else if let error = step["error"] {
            try request.from.send(answer(to: request.id, ["ok": .bool(false), "error": error]))
        }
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
        case "removed_by": return app.state.removedBy.map(JSONValue.string) ?? .null
        case "files": return .number(Double(storage.stores[computerId]?.count ?? 0))
        case "attempts": return .number(Double(world.opened.count))
        case "connections": return .number(Double(world.connections.count))
        case "pings":
            defer { pings = [] }
            return .array(pings)
        case "results": return .object(results)
        default: return try look(what, try computer().state)
        }
    }

    private func look(_ what: String, _ state: ComputerState) throws -> JSONValue {
        switch what {
        case "status": .string(state.status.rawValue)
        case "name": .string(state.name)
        case "access": .string(state.access.rawValue)
        case "present": .bool(state.isPresent)
        case "drafts": encodeDrafts(state.drafts)
        case "outbox": encodeOutbox(state.outbox)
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

    private func describe(_ result: ActionResult) -> String {
        switch result {
        case .done: "done"
        case .offline: "offline"
        case .lost: "lost"
        case .refused(let code): code.rawValue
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
