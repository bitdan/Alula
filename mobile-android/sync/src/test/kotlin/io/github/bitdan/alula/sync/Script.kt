package io.github.bitdan.alula.sync

import io.github.bitdan.alula.connection.Cancellable
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.connection.PairResult
import io.github.bitdan.alula.protocol.Delivery
import io.github.bitdan.alula.protocol.Platform
import io.github.bitdan.alula.protocol.count
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.flag
import io.github.bitdan.alula.protocol.list
import io.github.bitdan.alula.protocol.parsePairingLink
import io.github.bitdan.alula.protocol.text
import io.github.bitdan.alula.protocol.textOrNull
import io.github.bitdan.alula.protocol.toBase64Url
import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

fun readBehavior(file: String): JsonElement = Json.parseToJsonElement(File(System.getProperty("alula.behavior"), "$file.json").readText())

/** Plays one script of protocol/behavior, see the README there. */
class Script(script: JsonElement) {
    val name = script.fields()["name"].text()
    private val setup = script.fields()["after"].textOrNull()?.let { readBehavior("setups").fields().getValue(it).list() }.orEmpty()
    private val steps = script.fields()["steps"].list()
    private class Request(val from: World.Connection, val id: String, val op: String, val args: JsonElement?)

    private val world = World()
    private val storage = MemoryStorage()
    private lateinit var tools: World.App
    private var app = newApp()
    private var pairing: Cancellable? = null
    private var ignoresPings = false
    private val requests = ArrayDeque<Request>()
    private val pings = mutableListOf<JsonElement>()
    private val names = mutableMapOf<String, String>()
    private val results = mutableMapOf<String, JsonElement>()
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
        return PairedComputers(storage, tools, Platform.Android, "test").also { it.load() }
    }

    private fun play(value: JsonElement) {
        val step = value.fields()
        when (step.keys.first()) {
            "app" -> act(step["app"].text(), step)
            "host" -> world.hosts[step["host"].text()] = World.HostState.entries.first { it.name.lowercase() == step["is"].text() }
            "pass" -> world.pass(step["pass"].count())
            "cut" -> world.connections.toList().forEach { it.cut() }
            "ignore_pings" -> ignoresPings = step["ignore_pings"].flag()
            "event" -> world.connections.last().send(named(JsonObject(step + ("t" to JsonPrimitive("event")))))
            "hello" -> greet(step["hello"].fields())
            "request" -> takeRequest(step)
            "answer" -> {
                val outcome = JsonObject(mapOf("ok" to JsonPrimitive(true), "data" to step.getValue("data")))
                world.connections.last().send(answerTo(names.getValue(step["answer"].text()), outcome))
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
                val link = "alula://pair?v=1&k=$computerId&s=$secret&a=$addresses"
                pairing = app.pair(parsePairingLink(link), "Test") { results["pair"] = JsonPrimitive(describe(it)) }
            }
            "cancel_pairing" -> pairing?.cancel()
            // The system ends the app without a word, and the user opens it again.
            "restart" -> {
                tools.kill()
                app = newApp()
            }
            "foreground" -> app.setForeground(true)
            "background" -> app.setForeground(false, keepAlive = step["kept"].flag())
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
            "retry_message" -> computer.retryMessage(names.getValue(step["message"].text()))
            "discard_message" -> computer.discardMessage(names.getValue(step["message"].text()))
            "stop_turn" -> computer.stopTurn(session, report)
            "next_queued" -> computer.sendNextQueued(session, report)
            "seen" -> computer.markSeen(session)
            else -> error("Unknown action")
        }
    }

    private fun greet(changes: Map<String, JsonElement>) {
        val request = next("hello")
        val usual = """{"protocol": 1, "epoch": "one", "access": "operate", "computer": {"name": "PC"}, "sessions": []}"""
        val data = JsonObject(Json.parseToJsonElement(usual).fields() + changes)
        request.from.send(answerTo(request.id, JsonObject(mapOf("ok" to JsonPrimitive(true), "data" to data))))
    }

    private fun takeRequest(step: Map<String, JsonElement>) {
        val request = next(step["request"].text())
        step["args"]?.let { compare("args", it, request.args ?: JsonNull) }
        step["id"].textOrNull()?.let { name -> check(names.getOrPut(name) { request.id } == request.id) { "Another id: ${request.id}" } }
        val answer = when {
            "data" in step -> JsonObject(mapOf("ok" to JsonPrimitive(true), "data" to step.getValue("data")))
            "error" in step -> JsonObject(mapOf("ok" to JsonPrimitive(false), "error" to step.getValue("error")))
            else -> return
        }
        request.from.send(answerTo(request.id, answer))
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
            "removed_by" -> JsonPrimitive(paired.removedBy)
            "files" -> JsonPrimitive(storage.stores[computerId].orEmpty().size)
            "attempts" -> JsonPrimitive(world.opened.size)
            "connections" -> JsonPrimitive(world.connections.size)
            "pings" -> JsonArray(pings.toList()).also { pings.clear() }
            "results" -> JsonObject(results.toMap())
            "status" -> JsonPrimitive(describe(state.status))
            "name" -> JsonPrimitive(state.name)
            "access" -> JsonPrimitive(state.access.wire)
            "present" -> JsonPrimitive(state.isPresent)
            "drafts" -> encodeDrafts(state.drafts)
            "outbox" -> encodeOutbox(state.outbox)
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
                check(known == actual) { "$where should be $known but is $actual" }
            }
        }
    }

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
    }

    private fun describe(result: PairResult) = when (result) {
        is PairResult.Paired -> result.access.wire
        is PairResult.Refused -> result.code.wire
        PairResult.Unreachable -> "unreachable"
    }
}
