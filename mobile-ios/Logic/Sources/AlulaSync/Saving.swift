import AlulaConnection
import AlulaProtocol

// What is kept on this device. Sessions and entries are written the way the computer sends them, so
// reading them back follows the same rules: a field that a later version adds gets its default.

@LogicActor
extension Store {
    func readJson(_ name: String) -> JSONValue? {
        read(name).flatMap { try? parseJson($0) }
    }

    func writeJson(_ name: String, _ value: JSONValue) {
        write(name, AlulaProtocol.writeJson(value))
    }
}

struct SavedComputer {
    var epoch: String
    var name: String
    var access: Access
    var imageLimits: ImageLimits?
    var sessions: [LocalSession]
}

/// Cards may be answered elsewhere while this device is away, so they are never shown from the cache.
func encodeComputer(epoch: String, _ state: ComputerState) -> JSONValue {
    record([
        "epoch": .string(epoch),
        "name": .string(state.name),
        "access": .string(state.access.rawValue),
        "images": state.imageLimits.map { record(["count": number($0.count), "bytes": number($0.bytes)]) },
        "sessions": .array(state.sessions.map {
            record(["key": .string($0.key), "gone": .bool($0.isGone), "session": encodeSession($0.session)])
        }),
    ])
}

func decodeComputer(_ value: JSONValue?) -> SavedComputer {
    let saved = value.fields
    let sessions = saved["sessions"].list.map { item in
        let local = JSONValue?(item).fields
        return LocalSession(key: local["key"].text, session: decodeSession(local["session"]), isGone: local["gone"].flag)
    }
    return SavedComputer(
        epoch: saved["epoch"].text,
        name: saved["name"].text,
        access: decodeAccess(saved["access"]),
        imageLimits: decodeImageLimits(saved["images"]),
        sessions: sessions
    )
}

func encodeOutbox(_ messages: [OutgoingMessage]) -> JSONValue {
    .array(messages.map { message in
        record([
            "id": .string(message.id),
            "session": .string(message.sessionKey),
            "text": .string(message.text),
            "when": .string(message.delivery.rawValue),
            "created": number(message.createdAt),
            "state": .string(message.state.rawValue),
            "epoch": text(message.epoch),
            "failure": text(message.failure.map(name(of:))),
            "images": encodeImages(message.images),
            "uploaded_to": text(message.uploadedTo),
        ])
    })
}

func decodeOutbox(_ value: JSONValue?) -> [OutgoingMessage] {
    value.list.map { item in
        let saved = JSONValue?(item).fields
        return OutgoingMessage(
            id: saved["id"].text,
            sessionKey: saved["session"].text,
            text: saved["text"].text,
            delivery: Delivery(rawValue: saved["when"].text) ?? .queue,
            createdAt: saved["created"].count,
            state: SendState(rawValue: saved["state"].text) ?? .unsure,
            epoch: saved["epoch"].textOrNil,
            failure: saved["failure"].textOrNil.map(failure(named:)),
            images: decodeImages(saved["images"]),
            uploadedTo: saved["uploaded_to"].textOrNil
        )
    }
}

func name(of failure: SendFailure) -> String {
    switch failure {
    case .refused(let code): code.rawValue
    case .sessionGone: "session_gone"
    case .storage: "storage"
    case .tooLong: "too_long"
    case .imageRefused: "image_refused"
    case .imageLost: "image_lost"
    }
}

private func failure(named name: String) -> SendFailure {
    switch name {
    case "session_gone": .sessionGone
    case "storage": .storage
    case "too_long": .tooLong
    case "image_refused": .imageRefused
    case "image_lost": .imageLost
    default: .refused(ErrorCode(rawValue: name) ?? .failed)
    }
}

func encodeDrafts(_ drafts: [String: Draft]) -> JSONValue {
    .object(drafts.mapValues { draft in
        record([
            "text": .string(draft.text),
            "quotes": .array(draft.quotes.map(JSONValue.string)),
            "images": encodeImages(draft.images),
        ])
    })
}

func decodeDrafts(_ value: JSONValue?) -> [String: Draft] {
    value.fields.mapValues { item in
        let saved = JSONValue?(item).fields
        let quotes = saved["quotes"].list.map { JSONValue?($0).text }
        return Draft(text: saved["text"].text, quotes: quotes, images: decodeImages(saved["images"]))
    }
}

private func encodeImages(_ images: [LocalImage]) -> JSONValue {
    .array(images.map {
        record([
            "id": .string($0.id), "size": number(Int64($0.size)), "thumbnail": .string($0.thumbnail),
            "picture": encodeEntryImage(.here($0.picture)),
        ])
    })
}

/// The way the computer writes it.
private func encodeEntryImage(_ image: EntryImage) -> JSONValue {
    switch image {
    case .here(let picture):
        record([
            "image": .string(picture.id), "width": number(Int64(picture.width)), "height": number(Int64(picture.height)),
            "bytes": number(picture.bytes),
        ])
    case .coming(let width, let height): record(["width": number(width.map { Int64($0) }), "height": number(height.map { Int64($0) })])
    case .missing(let why): record(["why": .string(why.rawValue)])
    }
}

private func decodeImages(_ value: JSONValue?) -> [LocalImage] {
    value.list.map { item in
        let saved = JSONValue?(item).fields
        var picture = Picture(id: "", width: 0, height: 0, bytes: 0)
        if case .here(let known) = decodeEntryImage(saved["picture"]) { picture = known }
        return LocalImage(id: saved["id"].text, size: Int(saved["size"].count), thumbnail: saved["thumbnail"].text, picture: picture)
    }
}

func encodeConversation(_ conversation: Conversation) -> JSONValue {
    record([
        "gen": .string(conversation.gen),
        "rev": number(conversation.rev),
        "more": .bool(conversation.more),
        "entries": .array(conversation.entries.map(encodeEntry)),
    ])
}

func decodeConversation(_ value: JSONValue?) -> Conversation {
    let saved = value.fields
    return Conversation(
        gen: saved["gen"].text, rev: saved["rev"].count, more: saved["more"].flag, entries: saved["entries"].list.map { decodeEntry($0) }
    )
}

private func encodeSession(_ session: Session) -> JSONValue {
    let abilities = Ability.allCases.filter(session.abilities.contains).map(\.rawValue)
    let fields: [String: JSONValue?] = [
        "id": .string(session.id),
        "record": text(session.record),
        "title": .string(session.title),
        "agent": .string(session.agent),
        "folder": .string(session.folder),
        "project": session.project.map { record(["path": .string($0.path), "name": .string($0.name)]) },
        "branch": text(session.branch),
        "state": .string(session.state.rawValue),
        "since": number(session.since),
        "touched": number(session.touched),
        "mode": .string(session.mode),
        "full_auto": .bool(session.fullAuto),
        "modes": .array(session.modes.map(encodeMode)),
        "model": text(session.model),
        "effort": .string(session.effort),
        "carry": .array(session.carry.map(JSONValue.string)),
        "can": .array(([session.canSteer ? "steer" : "", session.fork.rawValue].filter { !$0.isEmpty } + abilities).map(JSONValue.string)),
        "queue": .array(session.queue.map(encodeQueued)),
        "held": .bool(session.held),
        "muted": .bool(session.muted),
        "pinned": .bool(session.pinned),
        "unread": .bool(session.unread),
        "background": .bool(session.background),
        "pulls": session.pulls.map { record(["count": number($0.count), "state": text($0.state?.rawValue)]) },
    ]
    return record(fields)
}

private func encodeMode(_ mode: PermissionMode) -> JSONValue {
    record(["id": .string(mode.id), "name": .string(mode.name), "full_auto": .bool(mode.fullAuto)])
}

private func encodeQueued(_ queued: QueuedMessage) -> JSONValue {
    record(["text": .string(queued.text), "sent": text(queued.sent), "cut": number(queued.cut), "images": number(Int64(queued.images))])
}

private func encodeEntry(_ entry: Entry) -> JSONValue {
    let fields: [String: JSONValue?] = [
        "id": .string(entry.id),
        "at": number(entry.at),
        "rev": number(entry.rev),
        "kind": .string(entry.kind.rawValue),
        "text": .string(entry.text),
        "cut": number(entry.cut),
        "sent": text(entry.sent),
        "tool": entry.tool.map(encodeTool),
        "took": number(entry.took),
        "tokens": entry.tokens.map { record(["input": number($0.input), "output": number($0.output)]) },
        "ended": number(entry.ended),
        "revert": entry.canRevert ? .bool(true) : nil,
        "images": entry.images.isEmpty ? nil : .array(entry.images.map(encodeEntryImage)),
    ]
    return record(fields)
}

private func encodeTool(_ tool: ToolDetail) -> JSONValue {
    record([
        "title": .string(tool.title),
        "result": .string(tool.result),
        "state": .string(tool.state.rawValue),
        "detail": .string(tool.detail),
        "format": .string(tool.format.rawValue),
        "cut": number(tool.cut),
        "file": text(tool.file),
    ])
}

func record(_ fields: [String: JSONValue?]) -> JSONValue {
    .object(fields.compactMapValues { $0 })
}

func text(_ value: String?) -> JSONValue? {
    value.map(JSONValue.string)
}

private func number(_ value: Int64?) -> JSONValue? {
    value.map { .number(Double($0)) }
}
