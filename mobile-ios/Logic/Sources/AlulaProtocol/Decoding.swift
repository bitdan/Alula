// Turns what the computer sent into this app's types. A newer computer may send fields and kinds this
// version does not know: unknown fields are dropped and unknown kinds become what the protocol says to
// show instead. Nothing here throws.

private func known<T: RawRepresentable>(_ value: JSONValue?) -> T? where T.RawValue == String {
    value.textOrNil.flatMap(T.init(rawValue:))
}

public func decodeMessages(_ value: JSONValue, allowBatch: Bool, batchLimit: Int = RemoteWire.batchLimit) -> [ComputerMessage]? {
    let envelope = Optional(value).fields
    guard envelope["t"].text == "batch" else { return [decodeMessage(value)] }
    let messages = envelope["messages"].list
    guard allowBatch, messages.count <= batchLimit, (2...RemoteWire.batchLimit).contains(messages.count),
          messages.allSatisfy({ Optional($0).fields["t"].text == "event" }) else { return nil }
    return messages.map { decodeMessage($0) }
}

public func decodeMessage(_ value: JSONValue?) -> ComputerMessage {
    let message = value.fields
    switch message["t"].text {
    case "res":
        let outcome: Outcome = message["ok"].flag ? .success(message["data"]) : .failure(decodeError(message["error"]))
        return .response(id: message["id"].text, outcome: outcome)
    case "event":
        return decodeEvent(message["event"].text, message["data"])
    default:
        return .unknown
    }
}

private func decodeEvent(_ event: String, _ value: JSONValue?) -> ComputerMessage {
    let data = value.fields
    switch event {
    case "sessions":
        return .sessions(changed: data["changed"].list.map(decodeSession), removed: data["removed"].list.map(decodeText))
    case "entries":
        return .entries(session: data["session"].text, update: decodeEntries(value))
    case "progress":
        return .progress(session: data["session"].text, progress: decodeProgress(value))
    case "access":
        return .accessChanged(decodeAccess(data["access"]))
    case "present":
        return .presentChanged(data["present"].flag)
    case "addresses":
        return decodeAddresses(data["addresses"]).map(ComputerMessage.addressesChanged) ?? .unknown
    case "transfers":
        return .transfers(data["items"].list.map { decodeTransferItem($0) })
    case "bye":
        return .bye(known(data["reason"]))
    default:
        return .unknown
    }
}

private func decodeError(_ value: JSONValue?) -> RemoteError {
    let error = value.fields
    return RemoteError(code: known(error["code"]) ?? .failed, min: error["min"].numberOrNil, max: error["max"].numberOrNil)
}

// MARK: - What is in the answer to each request

/// The answer to `pair`.
public func decodePaired(_ data: JSONValue?) -> Access {
    decodeAccess(data.fields["access"])
}

public func decodeHello(_ data: JSONValue?) -> Hello {
    let hello = data.fields
    let computer = hello["computer"].fields
    var batchLimit = 1
    if case .number(let limit) = hello["capabilities"].fields[RemoteWire.batchCapability],
       let whole = Int(exactly: limit), (1...RemoteWire.batchLimit).contains(whole) {
        batchLimit = whole
    }
    return Hello(
        protocol: hello["protocol"].count,
        epoch: hello["epoch"].text,
        access: decodeAccess(hello["access"]),
        computer: ComputerInfo(name: computer["name"].text, version: computer["version"].text, platform: computer["platform"].text),
        addresses: decodeAddresses(hello["addresses"]),
        present: hello["present"].flag,
        images: decodeImageLimits(hello["images"]),
        sessions: hello["sessions"].list.map(decodeSession),
        canSeeArchive: hello["archive"].flag,
        canSeeFiles: hello["files"].flag,
        canSeeProgress: hello["progress"].flag,
        canFinish: hello["finish"].flag,
        transfer: decodeTransferLimits(hello["transfer"]),
        accepted: Set(hello["accepted"].list.compactMap { JSONValue?($0).textOrNil }),
        rejected: Set(hello["rejected"].list.compactMap { JSONValue?($0).textOrNil }),
        batchLimit: batchLimit,
        protobufAppend: hello["capabilities"].fields[RemoteWire.appendCapability].flag,
        zstd: hello["capabilities"].fields[RemoteWire.zstdCapability].flag
    )
}

/// The answer to `session.open`, and what is in an `entries` event.
public func decodeEntries(_ data: JSONValue?) -> EntriesUpdate {
    let update = data.fields
    return EntriesUpdate(
        gen: update["gen"].text,
        rev: update["rev"].count,
        reset: update["reset"].flag,
        more: update["more"].flag,
        entries: update["entries"].list.map(decodeEntry),
        append: update["append"].list.map(decodeAppend)
    )
}

/// The answer to `session.before`.
public func decodeEarlier(_ data: JSONValue?) -> EarlierEntries {
    EarlierEntries(entries: data.fields["entries"].list.map(decodeEntry), more: data.fields["more"].flag)
}

/// The answer to `entry.get`.
public func decodeFullEntry(_ data: JSONValue?) -> Entry {
    decodeEntry(data.fields["entry"])
}

/// The answer to `image.put`: how many bytes the computer has.
public func decodeHave(_ data: JSONValue?) -> Int64 {
    data.fields["have"].count
}

/// The answer to `message.send`.
public func decodeSentAs(_ data: JSONValue?) -> SentAs {
    known(data.fields["as"]) ?? .queued
}

/// The answer to `mode.set`.
public func decodeModeSet(_ data: JSONValue?) -> String {
    data.fields["mode"].text
}

/// The answer to `session.options`.
public func decodeModelOptions(_ data: JSONValue?) -> ModelOptions {
    let options = data.fields
    return ModelOptions(
        models: options["models"].list.map(decodeModel),
        model: options["model"].textOrNil,
        effort: options["effort"].textOrNil
    )
}

public func decodeStartOptions(_ data: JSONValue?) -> StartOptions {
    let options = data.fields
    return StartOptions(
        projects: options["projects"].list.map(decodeProject),
        agents: options["agents"].list.map(decodeAgentOptions),
        agent: options["agent"].text,
        canUseWorktree: options["worktree"].flag,
        canUseImages: options["images"].flag,
        canUseIssues: options["issues"].flag,
        canReuse: options["reuse"].flag
    )
}

public func decodeFolders(_ data: JSONValue?) -> Folders {
    let folders = data.fields
    return Folders(
        path: folders["path"].textOrNil,
        parent: folders["parent"].textOrNil,
        folders: folders["folders"].list.map(decodeProject),
        more: folders["more"].flag
    )
}

/// The answer to `changes.list`.
public func decodeChanges(_ data: JSONValue?) -> Changes {
    let changes = data.fields
    return Changes(base: changes["base"].textOrNil, files: changes["files"].list.map(decodeChangedFile), more: changes["more"].flag)
}

/// The answer to `changes.diff`.
public func decodeDiff(_ data: JSONValue?) -> FileContent {
    decodeContent(data, "diff")
}

/// The answer to `file.read`.
public func decodeFile(_ data: JSONValue?) -> FileContent {
    decodeContent(data, "text")
}

private func decodeContent(_ data: JSONValue?, _ name: String) -> FileContent {
    let content = data.fields
    let text = content[name].textOrNil
    let unseen: Unseen? = text == nil ? known(content["why"]) ?? .other : nil
    var preview: String?
    if name == "text", unseen == .binary, let encoded = content["preview"].textOrNil,
       (1...349528).contains(encoded.utf8.count) {
        preview = encoded
    }
    return FileContent(path: content["path"].text, text: text ?? "", cut: content["cut"].numberOrNil, unseen: unseen, preview: preview)
}

private func decodeChangedFile(_ value: JSONValue?) -> ChangedFile {
    let file = value.fields
    return ChangedFile(
        path: file["path"].text,
        from: file["from"].textOrNil,
        change: known(file["change"]) ?? .update,
        added: file["added"].numberOrNil,
        deleted: file["deleted"].numberOrNil,
        isGuess: file["guess"].flag,
        isOutside: file["outside"].flag
    )
}

/// What is in a `progress` event.
public func decodeProgress(_ data: JSONValue?) -> SessionProgress {
    let progress = data.fields
    return SessionProgress(
        plan: progress["plan"].list.map(decodeStep),
        agents: progress["agents"].list.map(decodeSubagent),
        tasks: progress["tasks"].list.map(decodeTask),
        more: progress["more"].flag
    )
}

private func decodeStep(_ value: JSONValue?) -> PlanStep {
    PlanStep(text: value.fields["text"].text, state: known(value.fields["state"]) ?? .pending)
}

private func decodeSubagent(_ value: JSONValue?) -> Subagent {
    let agent = value.fields
    return Subagent(title: agent["title"].text, state: known(agent["state"]) ?? .done, since: agent["since"].count, took: agent["took"].numberOrNil)
}

private func decodeTask(_ value: JSONValue?) -> BackgroundTask {
    let task = value.fields
    return BackgroundTask(
        id: task["id"].text,
        title: task["title"].text,
        state: known(task["state"]) ?? .unknown,
        since: task["since"].count,
        took: task["took"].numberOrNil,
        exit: task["exit"].numberOrNil,
        error: task["error"].textOrNil,
        isStopping: task["stopping"].flag,
        stopError: task["stop_error"].textOrNil
    )
}

/// The answer to `task.output`: `known` when it says that nothing has changed since.
public func decodeTaskOutput(_ data: JSONValue?, known: TaskOutput? = nil) -> TaskOutput {
    let output = data.fields
    if output["same"].flag, let known { return known }
    return TaskOutput(
        task: output["task"].text,
        mark: output["mark"].text,
        command: output["command"].textOrNil,
        isCommandCut: output["command_cut"].flag,
        output: output["output"].text,
        isCut: output["cut"].flag,
        isUnreadable: output["unreadable"].flag
    )
}

/// The answer to `pull.list`.
public func decodePulls(_ data: JSONValue?) -> PullRequests {
    PullRequests(pulls: data.fields["pulls"].list.map(decodePull), more: data.fields["more"].flag)
}

func decodePull(_ value: JSONValue?) -> PullRequest {
    let pull = value.fields
    return PullRequest(
        number: pull["number"].count,
        repo: pull["repo"].text,
        url: pull["url"].text,
        title: pull["title"].textOrNil,
        state: known(pull["state"]),
        added: pull["added"].numberOrNil,
        deleted: pull["deleted"].numberOrNil
    )
}

/// The answer to `archive.list`.
public func decodeArchive(_ data: JSONValue?) -> Archive {
    Archive(sessions: data.fields["sessions"].list.map(decodeArchived), more: data.fields["more"].flag)
}

/// The answer to `quota.get`.
public func decodeQuotas(_ data: JSONValue?) -> [Quota] {
    data.fields["agents"].list.map(decodeQuota).filter { !$0.windows.isEmpty }
}

private func decodeQuota(_ value: JSONValue?) -> Quota {
    Quota(agent: value.fields["agent"].text, windows: value.fields["windows"].list.map(decodeQuotaWindow))
}

private func decodeQuotaWindow(_ value: JSONValue?) -> QuotaWindow {
    let window = value.fields
    return QuotaWindow(name: window["name"].text, left: Int(min(100, max(0, window["left"].count))), resets: window["resets"].numberOrNil)
}

/// The answer to `session.start`, `session.carry`, `session.fork` and `archive.restore`: the session that is listed now.
public func decodeStarted(_ data: JSONValue?) -> String {
    data.fields["session"].text
}

// MARK: - Parts

private func decodeText(_ value: JSONValue?) -> String {
    value.text
}

/// An access level this version does not know gets the least rights.
public func decodeAccess(_ value: JSONValue?) -> Access {
    known(value) ?? .read
}

/// What a pairing link would not take is left out. Nil when nothing remains: that never means there is no address.
public func decodeAddresses(_ value: JSONValue?) -> [String]? {
    var addresses: [String] = []
    for one in value.list {
        let address = decodeText(one)
        if addresses.count < maxAddresses && isAddress(address) && !addresses.contains(address) { addresses.append(address) }
    }
    return addresses.isEmpty ? nil : addresses
}

public func decodeImageLimits(_ value: JSONValue?) -> ImageLimits? {
    let limits = ImageLimits(count: value.fields["count"].count, bytes: value.fields["bytes"].count)
    return limits.count > 0 && limits.bytes > 0 ? limits : nil
}

public func decodeSession(_ value: JSONValue?) -> Session {
    let session = value.fields
    return Session(
        id: session["id"].text,
        record: session["record"].textOrNil,
        title: session["title"].text,
        agent: session["agent"].text,
        folder: session["folder"].text,
        project: decodeProjectOrNil(session["project"]),
        branch: session["branch"].textOrNil,
        state: known(session["state"]) ?? .idle,
        since: session["since"].numberOrNil,
        touched: session["touched"].count,
        resultAt: session["result_at"].numberOrNil,
        quietDone: session["quiet_done"].flag,
        mode: session["mode"].text,
        fullAuto: session["full_auto"].flag,
        modes: session["modes"].list.map(decodeMode),
        model: session["model"].textOrNil,
        effort: session["effort"].text,
        carry: session["carry"].list.map(decodeText),
        canSteer: session["can"].list.contains(.string("steer")),
        fork: session["can"].list.compactMap { ForkScope(rawValue: JSONValue?($0).text) }.first ?? .nowhere,
        queue: session["queue"].list.map(decodeQueued),
        held: session["held"].flag,
        cards: session["cards"].list.map(decodeCard),
        muted: session["muted"].flag,
        abilities: decodeAbilities(session["can"]),
        pinned: session["pinned"].flag,
        unread: session["unread"].flag,
        background: session["background"].flag,
        pulls: decodePullSummary(session["pulls"]),
        brief: decodeBrief(session["brief"])
    )
}

private func decodeBrief(_ value: JSONValue?) -> Brief? {
    let brief = value.fields
    let text = brief["text"].text
    guard !text.isEmpty else { return nil }
    let (step, steps) = (brief["step"].count, brief["steps"].count)
    return step >= 1 && step <= steps ? Brief(text: text, step: step, steps: steps) : Brief(text: text)
}

private func decodePullSummary(_ value: JSONValue?) -> PullSummary? {
    let summary = PullSummary(count: value.fields["count"].count, state: known(value.fields["state"]))
    return summary.count > 0 ? summary : nil
}

private func decodeArchived(_ value: JSONValue?) -> ArchivedSession {
    let session = value.fields
    return ArchivedSession(
        record: session["record"].text,
        title: session["title"].text,
        agent: session["agent"].text,
        folder: session["folder"].text,
        project: decodeProjectOrNil(session["project"]),
        branch: session["branch"].textOrNil,
        touched: session["touched"].count,
        abilities: decodeAbilities(session["can"]),
        summary: session["summary"].textOrNil,
        preview: session["preview"].flag
    )
}

public func decodeArchivePreview(_ data: JSONValue?) -> ArchivePreview {
    let messages = data.fields["messages"].list.compactMap { item -> ArchivePreview.Message? in
        let fields = JSONValue?(item).fields
        guard let role = ArchivePreview.Message.Role(rawValue: fields["role"].text), !fields["text"].text.isEmpty else { return nil }
        return ArchivePreview.Message(role: role, text: fields["text"].text)
    }
    return ArchivePreview(messages: messages, more: data.fields["more"].flag)
}

private func decodeAbilities(_ value: JSONValue?) -> Set<Ability> {
    Set(value.list.compactMap { Ability(rawValue: JSONValue?($0).text) })
}

private func decodeProjectOrNil(_ value: JSONValue?) -> Project? {
    value.fieldsOrNil == nil ? nil : decodeProject(value)
}

private func decodeProject(_ value: JSONValue?) -> Project {
    Project(path: value.fields["path"].text, name: value.fields["name"].text)
}

private func decodeMode(_ value: JSONValue?) -> PermissionMode {
    let mode = value.fields
    return PermissionMode(id: mode["id"].text, name: mode["name"].text, fullAuto: mode["full_auto"].flag)
}

private func decodeQueued(_ value: JSONValue?) -> QueuedMessage {
    let queued = value.fields
    return QueuedMessage(text: queued["text"].text, sent: queued["sent"].textOrNil, cut: queued["cut"].numberOrNil, images: Int(queued["images"].count))
}

private func decodeModel(_ value: JSONValue?) -> Model {
    let model = value.fields
    return Model(
        id: model["id"].text,
        name: model["name"].text,
        detail: model["detail"].text,
        efforts: model["efforts"].list.map(decodeEffort)
    )
}

private func decodeEffort(_ value: JSONValue?) -> Effort {
    Effort(id: value.fields["id"].text, name: value.fields["name"].text)
}

private func decodeAgentOptions(_ value: JSONValue?) -> AgentOptions {
    let agent = value.fields
    return AgentOptions(
        id: agent["id"].text,
        isMissing: agent["missing"].flag,
        options: decodeModelOptions(value),
        modes: agent["modes"].list.map(decodeMode),
        mode: agent["mode"].text,
        help: agent["help"].text
    )
}

public func decodeEntry(_ value: JSONValue?) -> Entry {
    let entry = value.fields
    let kind: EntryKind = known(entry["kind"]) ?? .note
    return Entry(
        id: entry["id"].text,
        at: entry["at"].count,
        rev: entry["rev"].count,
        kind: kind,
        text: entry["text"].text,
        cut: entry["cut"].numberOrNil,
        sent: entry["sent"].textOrNil,
        tool: kind == .tool ? decodeTool(entry["tool"]) : nil,
        took: entry["took"].numberOrNil,
        tokens: entry["tokens"].fieldsOrNil.map { Tokens(input: $0["input"].count, output: $0["output"].count) },
        ended: entry["ended"].numberOrNil,
        canRevert: entry["revert"].flag,
        images: entry["images"].list.map { decodeEntryImage($0) }
    )
}

private func decodeTool(_ value: JSONValue?) -> ToolDetail {
    let tool = value.fields
    return ToolDetail(
        title: tool["title"].text,
        result: tool["result"].text,
        state: known(tool["state"]) ?? .ok,
        detail: tool["detail"].text,
        format: known(tool["format"]) ?? .output,
        cut: tool["cut"].numberOrNil,
        file: tool["file"].textOrNil
    )
}

private func decodeAppend(_ value: JSONValue?) -> EntryAppend {
    let append = value.fields
    return EntryAppend(
        id: append["id"].text,
        base: append["base"].count,
        rev: append["rev"].count,
        text: append["text"].text,
        detail: append["detail"].text,
        cut: append["cut"].numberOrNil,
        detailCut: append["detail_cut"].numberOrNil
    )
}

private func decodeCard(_ value: JSONValue?) -> Card {
    let card = value.fields
    let content = decodeCardContent(card)
    let canDecide = switch content {
    case .questions, .computer: false
    default: true
    }
    return Card(
        id: card["id"].text,
        decisions: canDecide ? card["decisions"].list.compactMap(decodeDecision) : [],
        remember: canDecide ? known(card["remember"]) : nil,
        content: content
    )
}

private func decodeDecision(_ value: JSONValue?) -> Decision? {
    known(value)
}

private func decodeCardContent(_ card: [String: JSONValue]) -> CardContent {
    let text = card["text"].text
    let reason = card["reason"].text
    let folder = card["folder"].text
    switch card["kind"].text {
    case "command":
        return .command(command: card["command"].text, folder: folder, reason: reason)
    case "files":
        return .files(reason: reason, files: card["files"].list.map(decodeFileChange))
    case "permissions":
        return .permissions(reason: reason, permissions: card["permissions"].list.map(decodePermission))
    case "tool":
        return .tool(name: card["name"].text, detail: card["detail"].text)
    case "delegation":
        return .delegation(
            title: card["title"].text,
            text: text,
            folder: folder,
            worktree: card["worktree"].flag,
            mode: card["mode"].text
        )
    case "setup":
        return .setup(command: card["command"].text, folder: folder, repo: card["repo"].text, env: card["env"].list.map { ($0 as JSONValue?).text })
    case "plan":
        return .plan(text: text)
    case "question":
        return .questions(card["questions"].list.map(decodeQuestion))
    case "computer":
        return .computer(text: text)
    default:
        return .computer(text: "")
    }
}

private func decodeFileChange(_ value: JSONValue?) -> FileChange {
    let file = value.fields
    return FileChange(
        path: file["path"].text,
        change: known(file["change"]) ?? .update,
        diff: file["diff"].text,
        cut: file["cut"].numberOrNil
    )
}

private func decodePermission(_ value: JSONValue?) -> PermissionRequest {
    PermissionRequest(kind: value.fields["kind"].text, path: value.fields["path"].textOrNil)
}

private func decodeQuestion(_ value: JSONValue?) -> Question {
    let question = value.fields
    return Question(
        header: question["header"].text,
        question: question["question"].text,
        options: question["options"].list.map(decodeQuestionOption),
        multi: question["multi"].flag,
        other: question["other"].flag
    )
}

private func decodeQuestionOption(_ value: JSONValue?) -> QuestionOption {
    QuestionOption(label: value.fields["label"].text, description: value.fields["description"].text)
}
