import Foundation

// What the app says. What a request has no value for is left out, never sent as null.

public enum Platform: String, Sendable {
    case android
    case ios
}

/// When a message goes out while the agent is answering: after the turn, or into it.
public enum Delivery: String, Sendable {
    case queue
    case now
}

/// What the app already has of a conversation.
public struct KnownEntries: Equatable, Sendable {
    public var gen: String
    public var rev: Int64

    public init(gen: String, rev: Int64) {
        self.gen = gen
        self.rev = rev
    }
}

public struct QuestionAnswer: Equatable, Sendable {
    public var options: [Int]
    public var text: String

    public init(options: [Int], text: String) {
        self.options = options
        self.text = text
    }
}

public enum CardAnswer: Equatable, Sendable {
    /// `feedback` is only for turning down a plan.
    case decide(Decision, feedback: String? = nil)
    case answer([QuestionAnswer])
    case skip
}

public enum RemoteOperation: Equatable, Sendable {
    case pair(secret: String, name: String, platform: Platform)
    /// `address` is the one that led to the computer, which cannot always tell. `transfer`: this app can send and take files.
    case hello(protocol: Int, app: String, address: String, transfer: Bool = false)
    case ping(background: Bool = false)
    /// `progress`: also how far it is, until it is closed.
    case sessionOpen(session: String, known: KnownEntries? = nil, progress: Bool = false)
    case sessionClose(session: String)
    case sessionBefore(session: String, gen: String, before: String)
    case entryGet(session: String, gen: String, entry: String)
    /// `data` starts at byte `at` of an image of `size` bytes.
    case imagePut(image: String, size: Int, at: Int, data: [UInt8])
    case messageSend(session: String, text: String, delivery: Delivery, images: [String] = [])
    case turnStop(session: String)
    case queueNext(session: String)
    case answerCard(session: String, card: String, answer: CardAnswer)
    case modeSet(session: String, mode: String)
    case sessionOptions(session: String)
    /// What is nil stays as it is.
    case modelSet(session: String, model: String? = nil, effort: String? = nil)
    case startOptions
    case folderList(path: String? = nil)
    /// Without a `repo` that of the user, and without words to `search` for the latest.
    case issueList(project: String, repo: String? = nil, search: String? = nil)
    /// `issue` is a number, `#7` or a link.
    case issueGet(project: String, repo: String?, issue: String)
    case changesList(session: String)
    /// `path` as it was listed.
    case changesDiff(session: String, path: String)
    /// `path` starts at the folder of the session, or is a full one inside of it.
    case fileRead(session: String, path: String)
    /// `mark` is that of the output that is already here.
    case taskOutputGet(session: String, task: String, mark: String? = nil)
    /// Only this background task. The answer goes on.
    case taskStop(session: String, task: String)
    case pullList(session: String)
    /// Whether a pull request can be opened, and what it would be. Changes nothing.
    case pullReady(session: String)
    /// Has an agent write the title and the description.
    case pullWrite(session: String, mark: String)
    /// Pushes the branch and opens the pull request, if it is still what `mark` names.
    case pullCreate(session: String, mark: String, title: String, body: String, base: String, draft: Bool)
    case pullChecks(session: String, url: String)
    /// Prepares what would be sent to the agent.
    case pullHand(session: String, mark: String, what: HandOverKind)
    /// Sends what was prepared, as it was shown.
    case pullSend(session: String, hand: String)
    /// Takes back the question `entry` and all that came after it. Files stay as they are.
    case sessionRevert(session: String, gen: String, entry: String)
    /// What would be lost with the worktree. Changes nothing.
    case treeCheck(session: String)
    case treeRemove(session: String, mark: String, deletesBranch: Bool)
    /// What is nil is as usual on the computer. `issue` only together with `worktree`.
    case sessionStart(
        project: String,
        agent: String,
        text: String,
        model: String? = nil,
        effort: String? = nil,
        mode: String? = nil,
        worktree: Bool = false,
        images: [String] = [],
        issue: StartIssue? = nil,
        reuse: String? = nil
    )
    case sessionCarry(session: String, agent: String)
    /// `entry` is the last answer of a turn. Without it and `gen` it is the whole session.
    case sessionFork(session: String, gen: String? = nil, entry: String? = nil)
    case sessionPin(session: String, pinned: Bool)
    case sessionUnread(session: String, unread: Bool)
    /// An empty name brings back the title it had by itself.
    case sessionRename(session: String, name: String)
    /// `warned`: the user knows that background tasks stop.
    case sessionArchive(session: String, warned: Bool)
    /// `forever`: also what the agent keeps of it. `warned`: as in `sessionArchive`.
    case sessionDelete(session: String, forever: Bool, warned: Bool)
    case archiveList
    case archivePreview(record: String)
    case desktopUpdate(action: String, target: String)
    case schedule(action: String, id: String?, plan: SchedulePlan?)
    case quotaGet
    case archiveRestore(record: String)
    case archiveDelete(record: String, forever: Bool)
    case sessionSeen(session: String)
    case sessionMute(session: String, muted: Bool)
    /// The latest ones, or those before the item `before`.
    case transferList(peer: TransferPlace? = nil, before: String? = nil)
    case transferText(item: String, to: TransferPlace, text: String, replyTo: String? = nil)
    /// Asks whether a file is wanted.
    case transferOffer(item: String, to: TransferPlace, name: String, size: Int64, sha256: String, asFile: Bool = false)
    case transferCancel(item: String)
    /// This device has it, or with `why` could not take it.
    case transferFinish(item: String, why: TransferLoss? = nil)
    /// Only on a connection for files, like `transferGet`. The content follows the answer.
    case transferPut(item: String)
    /// The answer is followed by the content from byte `at` on.
    case transferGet(item: String, at: Int64)
    /// Only on a connection for pictures. `entry` has to list the picture `image`. The content follows the answer.
    case mediaGet(session: String, gen: String, entry: String, image: String, size: PictureSize)
}

extension RemoteOperation: CustomStringConvertible {
    /// The name only: the rest holds the pairing secret or what the user wrote.
    public var description: String { describe(self).0 }
}

/// The JSON of one request. Sending it again needs the same `id`.
public func encodeRequest(id: String, _ operation: RemoteOperation) -> [UInt8] {
    let (op, args) = describe(operation)
    return writeJson(record(["t": text("req"), "id": text(id), "op": text(op), "args": record(args)]))
}

private func describe(_ operation: RemoteOperation) -> (String, [String: JSONValue?]) {
    switch operation {
    case .pair(let secret, let name, let platform):
        ("pair", ["secret": text(secret), "name": text(name), "platform": text(platform.rawValue)])
    case .hello(let version, let app, let address, let transfer):
        ("hello", [
            "protocol": number(version), "app": text(app), "address": text(address),
            "transfer": trueOrLeftOut(transfer),
            "capabilities": record([
                RemoteWire.batchCapability: number(RemoteWire.batchLimit),
                RemoteWire.appendCapability: .bool(true),
                RemoteWire.zstdCapability: .bool(true)
            ])
        ])
    case .ping(let background):
        ("ping", ["background": trueOrLeftOut(background)])
    case .sessionOpen(let session, let known, let progress):
        ("session.open", [
            "session": text(session),
            "gen": text(known?.gen),
            "rev": number(known?.rev),
            "progress": trueOrLeftOut(progress),
        ])
    case .sessionClose(let session):
        ("session.close", ["session": text(session)])
    case .sessionBefore(let session, let gen, let before):
        ("session.before", ["session": text(session), "gen": text(gen), "before": text(before)])
    case .entryGet(let session, let gen, let entry):
        ("entry.get", ["session": text(session), "gen": text(gen), "entry": text(entry)])
    case .imagePut(let image, let size, let at, let data):
        ("image.put", [
            "image": text(image),
            "size": number(size),
            "at": number(at),
            "data": text(Data(data).base64EncodedString()),
        ])
    case .messageSend(let session, let message, let delivery, let images):
        ("message.send", [
            "session": text(session),
            "text": text(message),
            "when": text(delivery.rawValue),
            "images": idsOrLeftOut(images),
        ])
    case .turnStop(let session):
        ("turn.stop", ["session": text(session)])
    case .queueNext(let session):
        ("queue.next", ["session": text(session)])
    case .answerCard(let session, let card, let answer):
        ("card.answer", ["session": text(session), "card": text(card), "answer": describeAnswer(answer)])
    case .modeSet(let session, let mode):
        ("mode.set", ["session": text(session), "mode": text(mode)])
    case .sessionOptions(let session):
        ("session.options", ["session": text(session)])
    case .modelSet(let session, let model, let effort):
        ("model.set", ["session": text(session), "model": text(model), "effort": text(effort)])
    case .startOptions:
        ("start.options", [:])
    case .folderList(let path):
        ("folder.list", ["path": text(path)])
    case .issueList(let project, let repo, let search):
        ("issue.list", ["project": text(project), "repo": text(repo), "search": text(search)])
    case .issueGet(let project, let repo, let issue):
        ("issue.get", ["project": text(project), "repo": text(repo), "issue": text(issue)])
    case .changesList(let session):
        ("changes.list", ["session": text(session)])
    case .changesDiff(let session, let path):
        ("changes.diff", ["session": text(session), "path": text(path)])
    case .fileRead(let session, let path):
        ("file.read", ["session": text(session), "path": text(path)])
    case .taskOutputGet(let session, let task, let mark):
        ("task.output", ["session": text(session), "task": text(task), "mark": text(mark)])
    case .taskStop(let session, let task):
        ("task.stop", ["session": text(session), "task": text(task)])
    case .pullList(let session):
        ("pull.list", ["session": text(session)])
    case .pullReady(let session):
        ("pull.ready", ["session": text(session)])
    case .pullWrite(let session, let mark):
        ("pull.write", ["session": text(session), "mark": text(mark)])
    case .pullCreate(let session, let mark, let title, let body, let base, let draft):
        ("pull.create", [
            "session": text(session),
            "mark": text(mark),
            "title": text(title),
            "body": text(body),
            "base": text(base),
            "draft": .bool(draft),
        ])
    case .pullChecks(let session, let url):
        ("pull.checks", ["session": text(session), "url": text(url)])
    case .pullHand(let session, let mark, let what):
        ("pull.hand", ["session": text(session), "mark": text(mark), "what": text(what.rawValue)])
    case .pullSend(let session, let hand):
        ("pull.send", ["session": text(session), "hand": text(hand)])
    case .sessionRevert(let session, let gen, let entry):
        ("session.revert", ["session": text(session), "gen": text(gen), "entry": text(entry)])
    case .treeCheck(let session):
        ("tree.check", ["session": text(session)])
    case .treeRemove(let session, let mark, let deletesBranch):
        ("tree.remove", ["session": text(session), "mark": text(mark), "delete_branch": .bool(deletesBranch)])
    case .sessionStart(let project, let agent, let message, let model, let effort, let mode, let worktree, let images, let issue, let reuse):
        ("session.start", [
            "project": text(project),
            "agent": text(agent),
            "text": text(message),
            "model": text(model),
            "effort": text(effort),
            "mode": text(mode),
            "worktree": trueOrLeftOut(worktree),
            "reuse": text(reuse),
            "images": idsOrLeftOut(images),
            "issue": issue.map { record(["mark": text($0.mark), "branch": text($0.branch)]) },
        ])
    case .sessionCarry(let session, let agent):
        ("session.carry", ["session": text(session), "agent": text(agent)])
    case .sessionFork(let session, let gen, let entry):
        ("session.fork", ["session": text(session), "gen": text(gen), "entry": text(entry)])
    case .sessionPin(let session, let pinned):
        ("session.pin", ["session": text(session), "pinned": .bool(pinned)])
    case .sessionUnread(let session, let unread):
        ("session.unread", ["session": text(session), "unread": .bool(unread)])
    case .sessionRename(let session, let name):
        ("session.rename", ["session": text(session), "name": text(name)])
    case .sessionArchive(let session, let warned):
        ("session.archive", ["session": text(session), "warned": .bool(warned)])
    case .sessionDelete(let session, let forever, let warned):
        ("session.delete", ["session": text(session), "forever": .bool(forever), "warned": .bool(warned)])
    case .archivePreview(let record):
        ("archive.preview", ["record": text(record)])
    case .archiveList:
        ("archive.list", [:])
    case .desktopUpdate(let action, let target):
        ("desktop.update", ["action": text(action), "target": text(target)])
    case .schedule(let action, let id, let plan):
        ("schedule.manage", ["action": text(action), "id": text(id),
            "name": text(plan?.name),
            "prompt": text(plan?.prompt),
            "project": text(plan?.project),
            "agent": text(plan?.agent),
            "mode": text(plan?.mode),
            "model": text(plan?.model),
            "effort": text(plan?.effort),
            "time": text(plan?.time),
            "repeat": text(plan?.recurrence),
        ])
    case .quotaGet:
        ("quota.get", [:])
    case .archiveRestore(let record):
        ("archive.restore", ["record": text(record)])
    case .archiveDelete(let record, let forever):
        ("archive.delete", ["record": text(record), "forever": .bool(forever)])
    case .sessionSeen(let session):
        ("session.seen", ["session": text(session)])
    case .sessionMute(let session, let muted):
        ("session.mute", ["session": text(session), "muted": .bool(muted)])
    case .transferList(let peer, let before):
        transferListRequest(peer, before)
    case .transferText(let item, let to, let content, let replyTo):
        transferTextRequest(item, to, content, replyTo)
    case .transferOffer(let item, let to, let name, let size, let sha256, let asFile):
        transferOfferRequest(item, to, name, size, sha256, asFile)
    case .transferCancel(let item):
        transferCancelRequest(item)
    case .transferFinish(let item, let why):
        transferFinishRequest(item, why)
    case .transferPut(let item):
        transferPutRequest(item)
    case .transferGet(let item, let at):
        transferGetRequest(item, at)
    case .mediaGet(let session, let gen, let entry, let image, let size):
        ("media.get", ["session": text(session), "gen": text(gen), "entry": text(entry), "image": text(image), "size": text(size.rawValue)])
    }
}

func describePlace(_ place: TransferPlace) -> JSONValue {
    switch place {
    case .me: record(["kind": text("me")])
    case .computer: record(["kind": text("computer")])
    case .device(let id, _): record(["kind": text("device"), "device": text(id)])
    }
}

private func describeAnswer(_ answer: CardAnswer) -> JSONValue {
    switch answer {
    case .decide(let decision, let feedback):
        record(["decision": text(decision.rawValue), "feedback": text(feedback)])
    case .answer(let answers):
        record(["answers": .array(answers.map { answer in
            record(["options": .array(answer.options.map { .number(Double($0)) }), "text": text(answer.text)])
        })])
    case .skip:
        record(["skip": .bool(true)])
    }
}

private func record(_ fields: [String: JSONValue?]) -> JSONValue {
    .object(fields.compactMapValues { $0 })
}

func text(_ value: String?) -> JSONValue? {
    value.map(JSONValue.string)
}

func number(_ value: (some BinaryInteger)?) -> JSONValue? {
    value.map { .number(Double($0)) }
}

extension RemoteOperation {
    /// A `sessionStart` with these images. Everything else stays as it is.
    public func with(images: [String]) -> RemoteOperation {
        guard case .sessionStart(let project, let agent, let text, let model, let effort, let mode, let worktree, _, let issue, let reuse) = self else { return self }
        return .sessionStart(
            project: project, agent: agent, text: text, model: model, effort: effort, mode: mode, worktree: worktree, images: images,
            issue: issue, reuse: reuse
        )
    }
}

private func idsOrLeftOut(_ ids: [String]) -> JSONValue? {
    ids.isEmpty ? nil : .array(ids.map(JSONValue.string))
}

func trueOrLeftOut(_ value: Bool) -> JSONValue? {
    value ? .bool(true) : nil
}
