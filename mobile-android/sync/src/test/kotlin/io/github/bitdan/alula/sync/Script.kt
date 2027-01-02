package io.github.bitdan.alula.sync

import io.github.bitdan.alula.connection.Cancellable
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.connection.PairResult
import io.github.bitdan.alula.notify.InView
import io.github.bitdan.alula.notify.NoticeSink
import io.github.bitdan.alula.notify.Notifier
import io.github.bitdan.alula.notify.ReceivedNotice
import io.github.bitdan.alula.notify.SessionNotice
import io.github.bitdan.alula.notify.SessionPlace
import io.github.bitdan.alula.notify.isBusy
import io.github.bitdan.alula.protocol.CardAnswer
import io.github.bitdan.alula.protocol.Decision
import io.github.bitdan.alula.protocol.Delivery
import io.github.bitdan.alula.protocol.FileContent
import io.github.bitdan.alula.protocol.HandOverKind
import io.github.bitdan.alula.protocol.Platform
import io.github.bitdan.alula.protocol.QuestionAnswer
import io.github.bitdan.alula.protocol.RemoteOperation
import io.github.bitdan.alula.protocol.StartIssue
import io.github.bitdan.alula.protocol.TaskOutput
import io.github.bitdan.alula.protocol.count
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.flag
import io.github.bitdan.alula.protocol.list
import io.github.bitdan.alula.protocol.parsePairingLink
import io.github.bitdan.alula.protocol.text
import io.github.bitdan.alula.protocol.textOrNull
import io.github.bitdan.alula.protocol.toBase64Url
import java.io.File
import java.util.Base64
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.doubleOrNull

fun readBehavior(file: String): JsonElement = Json.parseToJsonElement(File(System.getProperty("alula.behavior"), "$file.json").readText())

private fun JsonElement.numberOrNull(): Double? = (this as? JsonPrimitive)?.takeIf { !it.isString }?.doubleOrNull

internal fun questionAnswer(value: JsonElement): QuestionAnswer =
    QuestionAnswer(value.fields()["options"].list().map { it.count().toInt() }, value.fields()["text"].text())

/** Plays one script of protocol/behavior, see the README there. */
class Script(script: JsonElement) {
    val name = script.fields()["name"].text()
    private val setup = script.fields()["after"].textOrNull()?.let { readBehavior("setups").fields().getValue(it).list() }.orEmpty()
    private val steps = script.fields()["steps"].list()
    private class Request(val from: World.Connection, val id: String, val op: String, val args: JsonElement?)

    private val world = World()
    private val storage = MemoryStorage()
    private lateinit var tools: World.App
    private val notices = Notices()
    private lateinit var notifier: Notifier
    private var app = newApp()
    private var pairing: Cancellable? = null
    private var ignoresPings = false
    private val requests = ArrayDeque<Request>()
    private val pings = mutableListOf<JsonElement>()
    private val names = mutableMapOf<String, String>()
    private val results = mutableMapOf<String, JsonElement>()
    private val outputs = mutableMapOf<String, TaskOutput>()
    private var step = ""

    private val secret = toBase64Url(ByteArray(16))
    private val computerId get() = toBase64Url(world.computerKeys.publicKey)

    fun run() {
        world.onRequest = { from, message ->
            val request = message.fields()
            if (request["op"].text() == "ping") {
                pings += request["args"] ?: JsonNull
                if (!ignoresPings) from.send(answerTo(request["id"].text(), JsonObject(mapOf("ok" to JsonPrimitive(true)))))
            } else {
                requests += Request(from, request["id"].text(), request["op"].text(), request["args"])
            }
        }
        try {
            for ((number, value) in (setup + steps).withIndex()) {
                step = "${number + 1 - setup.size}: $value"
                play(value)
                world.pass()
            }
        } catch (problem: Throwable) {
            throw AssertionError("$name\nstep $step\n${problem.message}", problem)
        }
    }

    private fun newApp(): PairedComputers {
        tools = world.App()
        notices.shown.clear()
        return PairedComputers(storage, tools, Platform.Android, "test").also {
            notifier = Notifier(it, notices)
            it.watcher = notifier
            it.load()
        }
    }

    private fun play(value: JsonElement) {
        val step = value.fields()
        when (step.keys.first()) {
            "app" -> act(step["app"].text(), step)
            "host" -> world.hosts[step["host"].text()] = World.HostState.entries.first { it.name.lowercase() == step["is"].text() }
            "pass" -> world.pass(step["pass"].count())
            "wall_shift" -> world.wallShift += step["wall_shift"].count()
            "cut" -> world.connections.toList().forEach { it.cut() }
            "ignore_pings" -> ignoresPings = step["ignore_pings"].flag()
            "batch" -> world.connections.last().send(named(JsonObject(mapOf("t" to JsonPrimitive("batch"), "messages" to step.getValue("batch")))))
            "event" -> world.connections.last().send(named(JsonObject(step + ("t" to JsonPrimitive("event")))))
            "disk_full" -> storage.diskFull = step["disk_full"].flag()
            "hello" -> greet(named(step.getValue("hello")).fields())
            "request" -> takeRequest(step)
            "answer" -> {
                world.connections.last().send(answerTo(names.getValue(step["answer"].text()), checkNotNull(outcomeIn(step))))
            }
            "no_requests" -> check(requests.isEmpty()) { "Still there: ${requests.map { it.op }}" }
            "different" -> check(step["different"].list().map { names.getValue(it.text()) }.let { it.toSet().size == it.size })
            "expect" -> step["expect"].fields().forEach { (what, expected) -> compare(what, expected, look(what)) }
            else -> error("Unknown step")
        }
    }

    private val computer get() = app.state.value.computers.first { it.id == computerId }.computer

    private fun act(action: String, step: Map<String, JsonElement>) {
        val session = step["session"].text()
        val report = { result: ActionResult -> results[step["result"].text()] = JsonPrimitive(describe(result)) }
        when (action) {
            "pair" -> {
                val addresses = step["addresses"].list().joinToString(",") { it.text() }
                val link = "alula://pair?v=3&k=$computerId&s=$secret&a=$addresses"
                pairing = app.pair(parsePairingLink(link), "Test") { results["pair"] = JsonPrimitive(describe(it)) }
            }
            "cancel_pairing" -> pairing?.cancel()
            // The system ends the app without a word, and the user opens it again.
            "restart" -> {
                tools.kill()
                app = newApp()
            }
            "foreground" -> {
                notifier.setInView(InView.Everything)
                app.setForeground(true)
            }
            "background" -> {
                if (step["kept"].flag()) notifier.setInView(InView.Nothing)
                app.setForeground(false, keepAlive = step["kept"].flag())
            }
            "look_at" -> notifier.setInView(if (session.isEmpty()) InView.Everything else InView.Only(SessionPlace(computerId, session)))
            "open_notice" -> app.openSession(computerId, session)
            "settings" -> app.changeSettings { settings ->
                settings.copy(
                    staysConnected = step["stays_connected"]?.flag() ?: settings.staysConnected,
                    notifiesDone = step["notifies_done"]?.flag() ?: settings.notifiesDone,
                )
            }
            "opened" -> app.sessionOpened()
            "forget" -> app.forget(computerId)
            "network" -> app.setNetwork(step["on"].flag())
            "retry" -> computer.retryNow()
            "open" -> computer.openSession(session)
            "close" -> computer.closeSession(session)
            "earlier" -> computer.loadEarlier(session)
            "fetch" -> computer.fetchEntry(session, step["entry"].text()) { entry ->
                results[step["result"].text()] = JsonPrimitive(entry?.tool?.detail ?: entry?.text)
            }
            "draft" -> computer.setDraft(session, step["text"].text())
            "send" -> {
                val text = step["text"].text().repeat(maxOf(1, step["times"].count().toInt()))
                computer.sendMessage(session, text, if (step["when"].text() == "now") Delivery.Now else Delivery.Queue)
            }
            "retry_message", "discard_message" -> {
                val index = step["index"]?.let { computer.state.value.outbox[it.count().toInt()].id }
                val id = index ?: names.getValue(step["message"].text())
                if (step["app"].text() == "retry_message") computer.retryMessage(id) else computer.discardMessage(id)
            }
            "stop_turn" -> computer.stopTurn(session, report)
            "next_queued" -> computer.sendNextQueued(session, report)
            "seen" -> computer.markSeen(session)
            "answer_card" -> computer.answerCard(session, step["card"].text(), answerIn(step["answer"].fields()), report)
            "mode" -> computer.setMode(session, step["mode"].text(), report)
            "model" -> computer.setModel(session, step["model"].textOrNull(), step["effort"].textOrNull(), report)
            "mute" -> computer.setMuted(session, step["muted"].flag(), report)
            "model_options" -> computer.getModelOptions(session, reportAnswer(step) { options -> namesOf(options.models.map { it.id }) })
            "start_options" -> computer.getStartOptions(reportAnswer(step) { options -> namesOf(options.projects.map { it.path }) })
            "folders" -> computer.getFolders(step["path"].textOrNull(), reportAnswer(step) { all -> namesOf(all.folders.map { it.path }) })
            "issues" -> computer.getIssues(
                step["project"].text(), step["repo"].textOrNull(), step["search"].text(),
                reportAnswer(step) { list -> namesOf(list.stop?.let { listOf("${list.repo}: ${it.code}") } ?: list.issues.map { "${list.repo}#${it.number}" }) },
            )
            "issue" -> computer.getIssue(step["project"].text(), step["repo"].textOrNull(), step["issue"].text(), reportAnswer(step) { JsonPrimitive(it.title) })
            "start" -> {
                val chat = RemoteOperation.SessionStart(
                    step["project"].text(), step["agent"].text(), step["text"].text(), step["model"].textOrNull(),
                    worktree = step["worktree"].flag(),
                    issue = step["issue"]?.fields()?.let { StartIssue(it["mark"].text(), it["branch"].text()) },
                )
                computer.startSession(chat, reportAnswer(step, ::JsonPrimitive))
            }
            "fork" -> computer.forkSession(session, step["entry"].text(), reportAnswer(step, ::JsonPrimitive))
            "fork_all" -> computer.forkWhole(session, reportAnswer(step, ::JsonPrimitive))
            "pin" -> computer.setPinned(session, step["pinned"].flag(), report)
            "unread" -> computer.setUnread(session, step["unread"].flag(), report)
            "rename" -> computer.renameSession(session, step["name"].text(), report)
            "archive" -> computer.archiveSession(session, step["warned"].flag(), report)
            "delete" -> computer.deleteSession(session, step["forever"].flag(), step["warned"].flag(), report)
            "archive_preview" -> computer.previewArchived(step["record"].text(), reportAnswer(step) { preview -> namesOf(preview.messages.map { it.text }) })
            "archive_list" -> computer.getArchive(reportAnswer(step) { archive -> namesOf(archive.sessions.map { it.record }) })
            "restore" -> computer.restoreArchived(step["record"].text(), reportAnswer(step, ::JsonPrimitive))
            "delete_archived" -> computer.deleteArchived(step["record"].text(), step["forever"].flag(), report)
            "changes" -> computer.getChanges(session, reportAnswer(step) { changes -> namesOf(changes.files.map { it.path }) })
            "diff" -> computer.getDiff(session, step["path"].text(), reportAnswer(step, ::contentOf))
            "file" -> computer.readFile(session, step["path"].text(), reportAnswer(step, ::contentOf))
            "task_output" -> computer.getTaskOutput(
                session,
                step["task"].text(),
                step["known"]?.let { outputs.getValue(it.text()) },
                reportAnswer(step) { output ->
                    outputs[step["result"].text()] = output
                    JsonPrimitive(output.output)
                },
            )
            "stop_task" -> computer.stopTask(session, step["task"].text(), report)
            "pulls" -> computer.getPulls(session, reportAnswer(step) { all -> namesOf(all.pulls.map { it.url }) })
            "prepare_pull" -> computer.preparePull(session, reportAnswer(step) { JsonPrimitive(it.branch) })
            "write_pull" -> computer.writePull(session, step["mark"].text(), reportAnswer(step) { JsonPrimitive(it.title) })
            "create_pull" -> {
                val order = PullOrder(step["mark"].text(), step["title"].text(), step["body"].text(), step["base"].text(), step["draft"].flag())
                computer.createPull(session, order, reportAnswer(step) { JsonPrimitive(it.url) })
            }
            "pull_checks" -> computer.getPullDetail(session, step["url"].text(), reportAnswer(step) { detail -> namesOf(detail.checks.map { "${it.name}: ${it.state.wire}" }) })
            "prepare_hand" -> {
                val what = HandOverKind.entries.first { it.wire == step["what"].text() }
                computer.prepareHandOver(session, step["mark"].text(), what, reportAnswer(step) { JsonPrimitive(it.text) })
            }
            "send_hand" -> computer.sendHandOver(session, step["hand"].text(), report)
            "revert" -> computer.revertSession(session, step["entry"].text(), report)
            "check_tree" -> computer.checkTree(session, reportAnswer(step) { JsonPrimitive(it.branch) })
            "remove_tree" -> computer.removeTree(session, step["mark"].text(), step["delete_branch"].flag(), report)
            "carry" -> computer.carrySession(session, step["agent"].text(), reportAnswer(step, ::JsonPrimitive))
            "quote" -> computer.addQuote(session, step["text"].text())
            "remove_quote" -> computer.removeQuote(session, step["index"].count().toInt())
            "add_images" -> {
                val prepared = step["sizes"].list().map { PreparedImage(imageOf(it.count().toInt()), byteArrayOf(1), 4, 3) }
                results[step["result"].text()] = JsonPrimitive(computer.addImages(session, prepared))
                val kept = computer.state.value.drafts[session]?.images.orEmpty()
                step["ids"].list().forEachIndexed { index, name -> names[name.text()] = kept[index].id }
            }
            "remove_image" -> computer.removeImage(session, names.getValue(step["image"].text()))
            "delete_draft" -> computer.deleteDraft(session)
            "send_draft" -> computer.sendDraft(session, step["text"].text(), Delivery.Queue, step["for_images"].text())
            else -> error("Unknown action")
        }
    }

    private fun <T> reportAnswer(step: Map<String, JsonElement>, describe: (T) -> JsonElement): (Answer<T>) -> Unit = { answer ->
        results[step["result"].text()] = when (answer) {
            is Answer.Got -> describe(answer.value)
            is Answer.Failed -> JsonPrimitive(describe(answer.result))
        }
    }

    private fun contentOf(content: FileContent) = JsonPrimitive(content.unseen?.wire ?: content.text)

    private fun namesOf(ids: List<String>) = JsonArray(ids.map(::JsonPrimitive))

    private fun answerIn(answer: Map<String, JsonElement>): CardAnswer = when {
        "skip" in answer -> CardAnswer.Skip
        "answers" in answer -> CardAnswer.Answer(answer["answers"].list().map { questionAnswer(it) })
        else -> CardAnswer.Decide(Decision.entries.first { it.wire == answer["decision"].text() }, answer["feedback"].textOrNull())
    }

    private fun greet(changes: Map<String, JsonElement>) {
        val request = next("hello")
        val usual = """{"protocol": 3, "capabilities": {"eventBatch": 32}, "epoch": "one", "access": "operate", "computer": {"name": "PC"}, "sessions": []}"""
        val data = JsonObject(Json.parseToJsonElement(usual).fields() + changes)
        request.from.send(answerTo(request.id, JsonObject(mapOf("ok" to JsonPrimitive(true), "data" to data))))
    }

    private fun takeRequest(step: Map<String, JsonElement>) {
        val request = next(step["request"].text())
        step["args"]?.let { compare("args", it, request.args ?: JsonNull) }
        step["id"].textOrNull()?.let { name -> check(names.getOrPut(name) { request.id } == request.id) { "Another id: ${request.id}" } }
        if (request.op == "image.put") checkChunk(request.args.fields())
        outcomeIn(step)?.let { request.from.send(answerTo(request.id, it)) }
    }

    private fun outcomeIn(step: Map<String, JsonElement>): JsonObject? = when {
        "data" in step -> JsonObject(mapOf("ok" to JsonPrimitive(true), "data" to step.getValue("data")))
        "error" in step -> JsonObject(mapOf("ok" to JsonPrimitive(false), "error" to step.getValue("error")))
        else -> null
    }

    private fun imageOf(size: Int) = ByteArray(size) { (it % 251).toByte() }

    private fun checkChunk(args: Map<String, JsonElement>) {
        val at = args["at"].count().toInt()
        val size = args["size"].count().toInt()
        val expected = imageOf(size).copyOfRange(at, minOf(at + 30 * 1024, size))
        check(Base64.getDecoder().decode(args["data"].text()).contentEquals(expected)) { "Another piece of the picture" }
    }

    private fun next(op: String): Request {
        val request = checkNotNull(requests.removeFirstOrNull()) { "No request" }
        check(request.op == op) { "The request is ${request.op}" }
        return request
    }

    private fun answerTo(id: String, outcome: JsonObject) = JsonObject(outcome + mapOf("t" to JsonPrimitive("res"), "id" to JsonPrimitive(id)))

    /** With the ids that the names stand for. */
    private fun named(value: JsonElement): JsonElement = when (value) {
        is JsonObject -> JsonObject(value.mapValues { named(it.value) })
        is JsonArray -> JsonArray(value.map(::named))
        else -> names[value.textOrNull()]?.let(::JsonPrimitive) ?: value
    }

    // --- What the user would see

    private fun look(what: String): JsonElement {
        val paired = app.state.value
        val state by lazy { computer.state.value }
        return when (what) {
            "computers" -> JsonArray(paired.computers.map { JsonPrimitive(it.computer.state.value.name) })
            "addresses" -> namesOf(paired.computers.first { it.id == computerId }.addresses)
            "removed_by" -> JsonPrimitive(paired.removedBy)
            "files" -> JsonPrimitive(storage.stores[computerId].orEmpty().keys.count { !it.startsWith("picture") })
            "attempts" -> JsonPrimitive(world.opened.size)
            "connections" -> JsonPrimitive(world.connections.size)
            "pings" -> JsonArray(pings.toList()).also { pings.clear() }
            "results" -> JsonObject(results.toMap())
            "notices" -> JsonArray(notices.shown.values.map(::describe))
            "told" -> JsonPrimitive(notices.told).also { notices.told = 0 }
            "busy" -> JsonPrimitive(isBusy(state))
            "selected" -> JsonPrimitive(paired.selected?.let { paired.lastSessions[it.id] })
            "opening" -> JsonPrimitive(paired.isOpening)
            "settings" -> record(
                "stays_connected" to JsonPrimitive(paired.settings.staysConnected),
                "notifies_done" to JsonPrimitive(paired.settings.notifiesDone),
            )
            "status" -> JsonPrimitive(describe(state.status))
            "in_use" -> JsonPrimitive(state.address)
            "name" -> JsonPrimitive(state.name)
            "access" -> JsonPrimitive(state.access.wire)
            "present" -> JsonPrimitive(state.isPresent)
            "drafts" -> encodeDrafts(state.drafts)
            "outbox" -> encodeOutbox(state.outbox)
            "limits" -> JsonPrimitive(state.imageLimits?.count)
            "archive" -> JsonPrimitive(state.canSeeArchive)
            "sees_files" -> JsonPrimitive(state.canSeeFiles)
            "can_finish" -> JsonPrimitive(state.canFinish)
            "sees_progress" -> JsonPrimitive(state.canSeeProgress)
            "progress" -> JsonObject(
                state.conversations.mapValues { (_, view) ->
                    view.progress?.let { progress ->
                        record(
                            "plan" to namesOf(progress.plan.map { it.state.wire }),
                            "agents" to namesOf(progress.agents.map { it.state.wire }),
                            "tasks" to namesOf(progress.tasks.map { it.id }),
                        )
                    } ?: JsonNull
                },
            )
            "upload" -> state.upload?.let { record("message" to text(it.message), "progress" to JsonPrimitive(it.progress), "image" to JsonPrimitive(it.image), "fraction" to JsonPrimitive(it.fraction)) } ?: JsonNull
            "answered" -> namesOf(state.answeredCards.sorted())
            "sessions" -> encodeComputer("", state).fields().getValue("sessions")
            "views" -> JsonObject(state.conversations.mapValues { JsonPrimitive(it.value.state.name.lowercase()) })
            "entries" -> JsonObject(
                state.conversations.mapValues { (_, view) -> JsonArray(view.conversation?.entries.orEmpty().map { JsonPrimitive(it.text) }) },
            )
            "more" -> JsonObject(state.conversations.mapValues { JsonPrimitive(it.value.conversation?.more) })
            else -> error("Unknown: $what")
        }
    }

    /** Objects may have more than what is expected, lists may not. */
    private fun compare(where: String, expected: JsonElement, actual: JsonElement) {
        when {
            expected is JsonObject && actual is JsonObject ->
                expected.forEach { (key, value) -> compare("$where.$key", value, actual[key] ?: JsonNull) }
            expected is JsonArray && actual is JsonArray && expected.size == actual.size ->
                expected.zip(actual).forEachIndexed { index, (one, other) -> compare("$where[$index]", one, other) }
            else -> {
                val known = names[expected.textOrNull()]?.let(::JsonPrimitive) ?: expected
                val isSameNumber = known.numberOrNull() != null && known.numberOrNull() == actual.numberOrNull()
                check(known == actual || isSameNumber) { "$where should be $known but is $actual" }
            }
        }
    }

    private fun describe(notice: SessionNotice) = record(
        "session" to JsonPrimitive(notice.place.session),
        "kind" to JsonPrimitive(notice.kind.name.lowercase()),
        "agent" to JsonPrimitive(notice.agent),
        "title" to JsonPrimitive(notice.title),
        "card" to JsonPrimitive(notice.card?.let { it::class.simpleName?.lowercase() }),
    )

    private fun describe(status: LinkStatus) = when (status) {
        LinkStatus.NoNetwork -> "no_network"
        LinkStatus.UpdateApp -> "update_app"
        LinkStatus.UpdateComputer -> "update_computer"
        else -> status.name.lowercase()
    }

    private fun describe(result: ActionResult) = when (result) {
        ActionResult.Done -> "done"
        ActionResult.Offline -> "offline"
        ActionResult.Lost -> "lost"
        is ActionResult.Refused -> result.code.wire
        is ActionResult.Stopped -> result.stop.code
    }

    private fun describe(result: PairResult) = when (result) {
        is PairResult.Paired -> result.access.wire
        is PairResult.Refused -> result.code.wire
        PairResult.Unreachable -> "unreachable"
    }
}

/** The notifications of the system. */
private class Notices : NoticeSink {
    val shown = LinkedHashMap<SessionPlace, SessionNotice>()

    /** How often the user was called. */
    var told = 0

    override fun show(notice: SessionNotice) {
        shown[notice.place] = notice
        told += 1
    }

    override fun withdraw(place: SessionPlace) {
        checkNotNull(shown.remove(place)) { "Withdrawn twice" }
    }

    override fun show(notice: ReceivedNotice) = Unit

    override fun withdrawReceived(computer: String) = Unit
}
