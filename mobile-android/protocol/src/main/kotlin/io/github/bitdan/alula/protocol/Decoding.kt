package io.github.bitdan.alula.protocol

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive

// Turns what the computer sent into this app's types. A newer computer may send fields and kinds this
// version does not know: unknown fields are dropped and unknown kinds become what the protocol says to
// show instead. Nothing here throws.

private inline fun <reified T> known(value: JsonElement?): T? where T : Enum<T>, T : Wire {
    val name = value.textOrNull() ?: return null
    return enumValues<T>().find { it.wire == name }
}

public fun decodeMessages(value: JsonElement, allowBatch: Boolean, batchLimit: Int = RemoteWire.BATCH_LIMIT): List<ComputerMessage>? {
    val envelope = value.fields()
    if (envelope["t"].textOrNull() != "batch") return listOf(decodeMessage(value))
    val messages = envelope["messages"].list()
    if (!allowBatch || messages.size > batchLimit || messages.size !in 2..RemoteWire.BATCH_LIMIT || messages.any { it.fields()["t"].textOrNull() != "event" }) return null
    return messages.map(::decodeMessage)
}

public fun decodeMessage(value: JsonElement): ComputerMessage {
    val message = value.fields()
    return when (message["t"].textOrNull()) {
        "res" -> ComputerMessage.Response(
            message["id"].text(),
            if (message["ok"].flag()) Outcome.Success(message["data"]) else Outcome.Failure(decodeError(message["error"])),
        )
        "event" -> decodeEvent(message["event"].text(), message["data"])
        else -> ComputerMessage.Unknown
    }
}

private fun decodeEvent(event: String, value: JsonElement?): ComputerMessage {
    val data = value.fields()
    return when (event) {
        "sessions" -> ComputerMessage.Sessions(data["changed"].list().map(::decodeSession), data["removed"].list().map { it.text() })
        "entries" -> ComputerMessage.Entries(data["session"].text(), decodeEntries(value))
        "progress" -> ComputerMessage.Progress(data["session"].text(), decodeProgress(value))
        "access" -> ComputerMessage.AccessChanged(decodeAccess(data["access"]))
        "present" -> ComputerMessage.PresentChanged(data["present"].flag())
        "addresses" -> decodeAddresses(data["addresses"])?.let(ComputerMessage::AddressesChanged) ?: ComputerMessage.Unknown
        "transfers" -> ComputerMessage.Transfers(data["items"].list().map(::decodeTransferItem))
        "bye" -> ComputerMessage.Bye(known<ByeReason>(data["reason"]))
        else -> ComputerMessage.Unknown
    }
}

private fun decodeError(value: JsonElement?): RemoteError {
    val error = value.fields()
    return RemoteError(known<ErrorCode>(error["code"]) ?: ErrorCode.Failed, error["min"].numberOrNull(), error["max"].numberOrNull())
}

// --- What is in the answer to each request

/** The answer to `pair`. */
public fun decodePaired(data: JsonElement?): Access = decodeAccess(data.fields()["access"])

public fun decodeHello(data: JsonElement?): Hello {
    val hello = data.fields()
    val computer = hello["computer"].fields()
    val offered = hello["capabilities"].fields()[RemoteWire.BATCH_CAPABILITY] as? JsonPrimitive
    val limit = offered?.takeUnless { it.isString }?.content?.toDoubleOrNull()
    return Hello(
        protobufAppend = hello["capabilities"].fields()[RemoteWire.APPEND_CAPABILITY].flag(),
        zstd = hello["capabilities"].fields()[RemoteWire.ZSTD_CAPABILITY].flag(),
        batchLimit = limit?.takeIf { it % 1.0 == 0.0 && it >= 1 && it <= RemoteWire.BATCH_LIMIT }?.toInt() ?: 1,
        protocol = hello["protocol"].count(),
        epoch = hello["epoch"].text(),
        access = decodeAccess(hello["access"]),
        computer = ComputerInfo(computer["name"].text(), computer["version"].text(), computer["platform"].text()),
        addresses = decodeAddresses(hello["addresses"]),
        present = hello["present"].flag(),
        images = decodeImageLimits(hello["images"]),
        sessions = hello["sessions"].list().map(::decodeSession),
        canSeeArchive = hello["archive"].flag(),
        canSeeFiles = hello["files"].flag(),
        canSeeProgress = hello["progress"].flag(),
        canFinish = hello["finish"].flag(),
        transfer = decodeTransferLimits(hello["transfer"]),
        accepted = hello["accepted"].list().mapNotNull { it.textOrNull() }.toSet(),
        rejected = hello["rejected"].list().mapNotNull { it.textOrNull() }.toSet(),
    )
}

/** The answer to `session.open`, and what is in an `entries` event. */
public fun decodeEntries(data: JsonElement?): EntriesUpdate {
    val update = data.fields()
    return EntriesUpdate(
        gen = update["gen"].text(),
        rev = update["rev"].count(),
        reset = update["reset"].flag(),
        more = update["more"].flag(),
        entries = update["entries"].list().map(::decodeEntry),
        append = update["append"].list().map(::decodeAppend),
    )
}

/** The answer to `session.before`. */
public fun decodeEarlier(data: JsonElement?): EarlierEntries =
    EarlierEntries(data.fields()["entries"].list().map(::decodeEntry), data.fields()["more"].flag())

/** The answer to `entry.get`. */
public fun decodeFullEntry(data: JsonElement?): Entry = decodeEntry(data.fields()["entry"])

/** The answer to `image.put`, `transfer.put` and `transfer.get`: how many bytes the computer has. */
public fun decodeHave(data: JsonElement?): Long = data.fields()["have"].count()

/** The answer to `message.send`. */
public fun decodeSentAs(data: JsonElement?): SentAs = known<SentAs>(data.fields()["as"]) ?: SentAs.Queued

/** The answer to `mode.set`. */
public fun decodeModeSet(data: JsonElement?): String = data.fields()["mode"].text()

/** The answer to `session.options`. */
public fun decodeModelOptions(data: JsonElement?): ModelOptions {
    val options = data.fields()
    return ModelOptions(options["models"].list().map(::decodeModel), options["model"].textOrNull(), options["effort"].textOrNull())
}

public fun decodeStartOptions(data: JsonElement?): StartOptions {
    val options = data.fields()
    return StartOptions(
        projects = options["projects"].list().map(::decodeProject),
        agents = options["agents"].list().map(::decodeAgentOptions),
        agent = options["agent"].text(),
        canUseWorktree = options["worktree"].flag(),
        canUseImages = options["images"].flag(),
        canUseIssues = options["issues"].flag(),
        canReuse = options["reuse"].flag(),
    )
}

public fun decodeFolders(data: JsonElement?): Folders {
    val folders = data.fields()
    return Folders(
        path = folders["path"].textOrNull(),
        parent = folders["parent"].textOrNull(),
        folders = folders["folders"].list().map(::decodeProject),
        more = folders["more"].flag(),
    )
}

/** The answer to `changes.list`. */
public fun decodeChanges(data: JsonElement?): Changes {
    val changes = data.fields()
    return Changes(changes["base"].textOrNull(), changes["files"].list().map(::decodeChangedFile), changes["more"].flag())
}

/** The answer to `changes.diff`. */
public fun decodeDiff(data: JsonElement?): FileContent = decodeContent(data, "diff")

/** The answer to `file.read`. */
public fun decodeFile(data: JsonElement?): FileContent = decodeContent(data, "text")

private fun decodeContent(data: JsonElement?, name: String): FileContent {
    val content = data.fields()
    val text = content[name].textOrNull()
    val unseen = if (text == null) known<Unseen>(content["why"]) ?: Unseen.Other else null
    val preview = if (name == "text" && unseen == Unseen.Binary) {
        content["preview"].textOrNull()?.takeIf { it.length in 1..349528 }
    } else null
    return FileContent(content["path"].text(), text.orEmpty(), content["cut"].numberOrNull(), unseen, preview)
}

private fun decodeChangedFile(value: JsonElement): ChangedFile {
    val file = value.fields()
    return ChangedFile(
        path = file["path"].text(),
        from = file["from"].textOrNull(),
        change = known<ChangeKind>(file["change"]) ?: ChangeKind.Update,
        added = file["added"].numberOrNull(),
        deleted = file["deleted"].numberOrNull(),
        isGuess = file["guess"].flag(),
        isOutside = file["outside"].flag(),
    )
}

/** What is in a `progress` event. */
public fun decodeProgress(data: JsonElement?): SessionProgress {
    val progress = data.fields()
    return SessionProgress(
        plan = progress["plan"].list().map { PlanStep(it.fields()["text"].text(), known<StepState>(it.fields()["state"]) ?: StepState.Pending) },
        agents = progress["agents"].list().map(::decodeSubagent),
        tasks = progress["tasks"].list().map(::decodeTask),
        more = progress["more"].flag(),
    )
}

private fun decodeSubagent(value: JsonElement): Subagent {
    val agent = value.fields()
    return Subagent(agent["title"].text(), known<TaskState>(agent["state"]) ?: TaskState.Done, agent["since"].count(), agent["took"].numberOrNull())
}

private fun decodeTask(value: JsonElement): BackgroundTask {
    val task = value.fields()
    return BackgroundTask(
        id = task["id"].text(),
        title = task["title"].text(),
        state = known<TaskState>(task["state"]) ?: TaskState.Unknown,
        since = task["since"].count(),
        took = task["took"].numberOrNull(),
        exit = task["exit"].numberOrNull(),
        error = task["error"].textOrNull(),
        isStopping = task["stopping"].flag(),
        stopError = task["stop_error"].textOrNull(),
    )
}

/** The answer to `task.output`: [known] when it says that nothing has changed since. */
public fun decodeTaskOutput(data: JsonElement?, known: TaskOutput? = null): TaskOutput {
    val output = data.fields()
    if (output["same"].flag() && known != null) return known
    return TaskOutput(
        task = output["task"].text(),
        mark = output["mark"].text(),
        command = output["command"].textOrNull(),
        isCommandCut = output["command_cut"].flag(),
        output = output["output"].text(),
        isCut = output["cut"].flag(),
        isUnreadable = output["unreadable"].flag(),
    )
}

/** The answer to `pull.list`. */
public fun decodePulls(data: JsonElement?): PullRequests =
    PullRequests(data.fields()["pulls"].list().map(::decodePull), data.fields()["more"].flag())

internal fun decodePull(value: JsonElement?): PullRequest {
    val pull = value.fields()
    return PullRequest(
        number = pull["number"].count(),
        repo = pull["repo"].text(),
        url = pull["url"].text(),
        title = pull["title"].textOrNull(),
        state = known<PullState>(pull["state"]),
        added = pull["added"].numberOrNull(),
        deleted = pull["deleted"].numberOrNull(),
    )
}

/** The answer to `archive.list`. */
public fun decodeArchive(data: JsonElement?): Archive =
    Archive(data.fields()["sessions"].list().map(::decodeArchived), data.fields()["more"].flag())

/** The answer to `quota.get`. */
public fun decodeQuotas(data: JsonElement?): List<Quota> = data.fields()["agents"].list().mapNotNull { value ->
    val windows = value.fields()["windows"].list().map {
        val window = it.fields()
        QuotaWindow(window["name"].text(), window["left"].count().coerceIn(0, 100).toInt(), window["resets"].numberOrNull())
    }
    Quota(value.fields()["agent"].text(), windows).takeIf { windows.isNotEmpty() }
}

/** The answer to `session.start`, `session.carry`, `session.fork` and `archive.restore`: the session that is listed now. */
public fun decodeStarted(data: JsonElement?): String = data.fields()["session"].text()

// --- Parts

/** An access level this version does not know gets the least rights. */
public fun decodeAccess(value: JsonElement?): Access = known<Access>(value) ?: Access.Read

/** What a pairing link would not take is left out. Null when nothing remains: that never means there is no address. */
public fun decodeAddresses(value: JsonElement?): List<String>? =
    value.list().map { it.text() }.filter(::isAddress).distinct().take(MAX_ADDRESSES).ifEmpty { null }

public fun decodeImageLimits(value: JsonElement?): ImageLimits? {
    val limits = ImageLimits(value.fields()["count"].count(), value.fields()["bytes"].count())
    return limits.takeIf { it.count > 0 && it.bytes > 0 }
}

public fun decodeSession(value: JsonElement?): Session {
    val session = value.fields()
    return Session(
        id = session["id"].text(),
        record = session["record"].textOrNull(),
        title = session["title"].text(),
        agent = session["agent"].text(),
        folder = session["folder"].text(),
        project = decodeProjectOrNull(session["project"]),
        branch = session["branch"].textOrNull(),
        state = known<SessionState>(session["state"]) ?: SessionState.Idle,
        since = session["since"].numberOrNull(),
        touched = session["touched"].count(),
        resultAt = session["result_at"].numberOrNull(),
        quietDone = session["quiet_done"].flag(),
        mode = session["mode"].text(),
        fullAuto = session["full_auto"].flag(),
        modes = session["modes"].list().map(::decodeMode),
        model = session["model"].textOrNull(),
        effort = session["effort"].text(),
        carry = session["carry"].list().map { it.text() },
        canSteer = session["can"].list().any { it.textOrNull() == "steer" },
        fork = session["can"].list().firstNotNullOfOrNull { known<ForkScope>(it) } ?: ForkScope.None,
        queue = session["queue"].list().map(::decodeQueued),
        held = session["held"].flag(),
        cards = session["cards"].list().map(::decodeCard),
        muted = session["muted"].flag(),
        abilities = decodeAbilities(session["can"]),
        pinned = session["pinned"].flag(),
        unread = session["unread"].flag(),
        background = session["background"].flag(),
        pulls = decodePullSummary(session["pulls"]),
        brief = decodeBrief(session["brief"]),
    )
}

private fun decodeBrief(value: JsonElement?): Brief? {
    val brief = value.fields()
    val text = brief["text"].text().takeIf { it.isNotEmpty() } ?: return null
    val (step, steps) = brief["step"].count() to brief["steps"].count()
    return if (step in 1..steps) Brief(text, step, steps) else Brief(text)
}

private fun decodePullSummary(value: JsonElement?): PullSummary? =
    PullSummary(value.fields()["count"].count(), known<PullState>(value.fields()["state"])).takeIf { it.count > 0 }

private fun decodeArchived(value: JsonElement): ArchivedSession {
    val session = value.fields()
    return ArchivedSession(
        record = session["record"].text(),
        title = session["title"].text(),
        agent = session["agent"].text(),
        folder = session["folder"].text(),
        project = decodeProjectOrNull(session["project"]),
        branch = session["branch"].textOrNull(),
        touched = session["touched"].count(),
        abilities = decodeAbilities(session["can"]),
        summary = session["summary"].textOrNull()?.takeIf { it.isNotBlank() },
        preview = session["preview"].flag(),
    )
}

public fun decodeArchivePreview(data: JsonElement?): ArchivePreview {
    val messages = data.fields()["messages"].list().mapNotNull {
        val message = it.fields()
        val role = message["role"].text()
        val text = message["text"].text()
        if ((role == "user" || role == "agent") && text.isNotBlank()) ArchiveMessage(role == "user", text) else null
    }
    return ArchivePreview(messages, data.fields()["more"].flag())
}

private fun decodeAbilities(value: JsonElement?): Set<Ability> = value.list().mapNotNullTo(LinkedHashSet()) { known<Ability>(it) }

private fun decodeProjectOrNull(value: JsonElement?): Project? = value?.takeIf { it.fieldsOrNull() != null }?.let(::decodeProject)

private fun decodeProject(value: JsonElement): Project = Project(value.fields()["path"].text(), value.fields()["name"].text())

private fun decodeMode(value: JsonElement): PermissionMode {
    val mode = value.fields()
    return PermissionMode(mode["id"].text(), mode["name"].text(), mode["full_auto"].flag())
}

private fun decodeQueued(value: JsonElement): QueuedMessage {
    val queued = value.fields()
    return QueuedMessage(queued["text"].text(), queued["sent"].textOrNull(), queued["cut"].numberOrNull(), queued["images"].count().toInt())
}

private fun decodeModel(value: JsonElement): Model {
    val model = value.fields()
    val efforts = model["efforts"].list().map { Effort(it.fields()["id"].text(), it.fields()["name"].text()) }
    return Model(model["id"].text(), model["name"].text(), model["detail"].text(), efforts)
}

private fun decodeAgentOptions(value: JsonElement): AgentOptions {
    val agent = value.fields()
    return AgentOptions(
        id = agent["id"].text(),
        isMissing = agent["missing"].flag(),
        options = decodeModelOptions(value),
        modes = agent["modes"].list().map(::decodeMode),
        mode = agent["mode"].text(),
        help = agent["help"].text(),
    )
}

public fun decodeEntry(value: JsonElement?): Entry {
    val entry = value.fields()
    val kind = known<EntryKind>(entry["kind"]) ?: EntryKind.Note
    return Entry(
        id = entry["id"].text(),
        at = entry["at"].count(),
        rev = entry["rev"].count(),
        kind = kind,
        text = entry["text"].text(),
        cut = entry["cut"].numberOrNull(),
        sent = entry["sent"].textOrNull(),
        tool = if (kind == EntryKind.Tool) decodeTool(entry["tool"]) else null,
        took = entry["took"].numberOrNull(),
        tokens = entry["tokens"].fieldsOrNull()?.let { Tokens(it["input"].count(), it["output"].count()) },
        ended = entry["ended"].numberOrNull(),
        canRevert = entry["revert"].flag(),
        images = decodeImages(entry["images"]),
    )
}

private fun decodeTool(value: JsonElement?): ToolDetail {
    val tool = value.fields()
    return ToolDetail(
        title = tool["title"].text(),
        result = tool["result"].text(),
        state = known<ToolState>(tool["state"]) ?: ToolState.Ok,
        detail = tool["detail"].text(),
        format = known<ToolFormat>(tool["format"]) ?: ToolFormat.Output,
        cut = tool["cut"].numberOrNull(),
        file = tool["file"].textOrNull(),
    )
}

private fun decodeAppend(value: JsonElement): EntryAppend {
    val append = value.fields()
    return EntryAppend(
        id = append["id"].text(),
        base = append["base"].count(),
        rev = append["rev"].count(),
        text = append["text"].text(),
        detail = append["detail"].text(),
        cut = append["cut"].numberOrNull(),
        detailCut = append["detail_cut"].numberOrNull(),
    )
}

private fun decodeCard(value: JsonElement): Card {
    val card = value.fields()
    val content = decodeCardContent(card)
    val canDecide = content !is CardContent.Questions && content !is CardContent.Computer
    return Card(
        id = card["id"].text(),
        decisions = if (canDecide) card["decisions"].list().mapNotNull { known<Decision>(it) } else emptyList(),
        remember = if (canDecide) known<Remember>(card["remember"]) else null,
        content = content,
    )
}

private fun decodeCardContent(card: Map<String, JsonElement>): CardContent {
    val text = card["text"].text()
    val reason = card["reason"].text()
    val folder = card["folder"].text()
    return when (card["kind"].textOrNull()) {
        "command" -> CardContent.Command(card["command"].text(), folder, reason)
        "files" -> CardContent.Files(reason, card["files"].list().map(::decodeFileChange))
        "permissions" -> CardContent.Permissions(
            reason,
            card["permissions"].list().map { PermissionRequest(it.fields()["kind"].text(), it.fields()["path"].textOrNull()) },
        )
        "tool" -> CardContent.Tool(card["name"].text(), card["detail"].text())
        "delegation" -> CardContent.Delegation(card["title"].text(), text, folder, card["worktree"].flag(), card["mode"].text())
        "setup" -> CardContent.Setup(card["command"].text(), folder, card["repo"].text(), card["env"].list().map { it.text() })
        "plan" -> CardContent.Plan(text)
        "question" -> CardContent.Questions(card["questions"].list().map(::decodeQuestion))
        "computer" -> CardContent.Computer(text)
        else -> CardContent.Computer("")
    }
}

private fun decodeFileChange(value: JsonElement): FileChange {
    val file = value.fields()
    return FileChange(
        path = file["path"].text(),
        change = known<ChangeKind>(file["change"]) ?: ChangeKind.Update,
        diff = file["diff"].text(),
        cut = file["cut"].numberOrNull(),
    )
}

private fun decodeQuestion(value: JsonElement): Question {
    val question = value.fields()
    return Question(
        header = question["header"].text(),
        question = question["question"].text(),
        options = question["options"].list().map { QuestionOption(it.fields()["label"].text(), it.fields()["description"].text()) },
        multi = question["multi"].flag(),
        other = question["other"].flag(),
    )
}
