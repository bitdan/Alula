package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.Delivery
import io.github.bitdan.alula.protocol.Entry
import io.github.bitdan.alula.protocol.EntryImage
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.ImageLimits
import io.github.bitdan.alula.protocol.PermissionMode
import io.github.bitdan.alula.protocol.ProtocolException
import io.github.bitdan.alula.protocol.QueuedMessage
import io.github.bitdan.alula.protocol.Session
import io.github.bitdan.alula.protocol.count
import io.github.bitdan.alula.protocol.decodeAccess
import io.github.bitdan.alula.protocol.decodeEntry
import io.github.bitdan.alula.protocol.decodeEntryImage
import io.github.bitdan.alula.protocol.decodeImageLimits
import io.github.bitdan.alula.protocol.decodeSession
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.flag
import io.github.bitdan.alula.protocol.list
import io.github.bitdan.alula.protocol.parseJson
import io.github.bitdan.alula.protocol.text
import io.github.bitdan.alula.protocol.textOrNull
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

// What is kept on this device. Sessions and entries are written the way the computer sends them, so
// reading them back follows the same rules: a field that a later version adds gets its default.

internal fun Store.readJson(name: String): JsonElement? = try {
    read(name)?.let(::parseJson)
} catch (_: ProtocolException) {
    null
}

internal fun Store.writeJson(name: String, value: JsonElement) = write(name, value.toString().toByteArray())

internal class SavedComputer(
    val epoch: String,
    val name: String,
    val access: Access,
    val imageLimits: ImageLimits?,
    val sessions: List<LocalSession>,
)

/** Cards may be answered elsewhere while this device is away, so they are never shown from the cache. */
internal fun encodeComputer(epoch: String, state: ComputerState): JsonElement = record(
    "epoch" to text(epoch),
    "name" to text(state.name),
    "access" to text(state.access.wire),
    "images" to state.imageLimits?.let { record("count" to number(it.count), "bytes" to number(it.bytes)) },
    "sessions" to JsonArray(
        state.sessions.map { record("key" to text(it.key), "gone" to flag(it.isGone), "session" to encodeSession(it.session)) },
    ),
)

internal fun decodeComputer(value: JsonElement): SavedComputer {
    val saved = value.fields()
    val sessions = saved["sessions"].list().map {
        LocalSession(it.fields()["key"].text(), decodeSession(it.fields()["session"]), it.fields()["gone"].flag())
    }
    return SavedComputer(saved["epoch"].text(), saved["name"].text(), decodeAccess(saved["access"]), decodeImageLimits(saved["images"]), sessions)
}

internal fun encodeOutbox(messages: List<OutgoingMessage>): JsonElement = JsonArray(
    messages.map { message ->
        record(
            "id" to text(message.id),
            "session" to text(message.sessionKey),
            "text" to text(message.text),
            "when" to text(message.delivery.wire),
            "created" to number(message.createdAt),
            "state" to text(message.state.wire),
            "epoch" to text(message.epoch),
            "failure" to text(message.failure?.let(::nameOf)),
            "images" to encodeImages(message.images),
            "uploaded_to" to text(message.uploadedTo),
        )
    },
)

internal fun decodeOutbox(value: JsonElement): List<OutgoingMessage> = value.list().map {
    val saved = it.fields()
    OutgoingMessage(
        id = saved["id"].text(),
        sessionKey = saved["session"].text(),
        text = saved["text"].text(),
        delivery = Delivery.entries.find { one -> one.wire == saved["when"].text() } ?: Delivery.Queue,
        createdAt = saved["created"].count(),
        state = SendState.entries.find { one -> one.wire == saved["state"].text() } ?: SendState.Unsure,
        epoch = saved["epoch"].textOrNull(),
        failure = saved["failure"].textOrNull()?.let(::failureNamed),
        images = decodeImages(saved["images"]),
        uploadedTo = saved["uploaded_to"].textOrNull(),
    )
}

internal fun nameOf(failure: SendFailure): String = when (failure) {
    is SendFailure.Refused -> failure.code.wire
    SendFailure.SessionGone -> "session_gone"
    SendFailure.Storage -> "storage"
    SendFailure.TooLong -> "too_long"
    SendFailure.ImageRefused -> "image_refused"
    SendFailure.ImageLost -> "image_lost"
}

private fun failureNamed(name: String): SendFailure = when (name) {
    "session_gone" -> SendFailure.SessionGone
    "storage" -> SendFailure.Storage
    "too_long" -> SendFailure.TooLong
    "image_refused" -> SendFailure.ImageRefused
    "image_lost" -> SendFailure.ImageLost
    else -> SendFailure.Refused(ErrorCode.entries.find { it.wire == name } ?: ErrorCode.Failed)
}

internal fun encodeDrafts(drafts: Map<String, Draft>): JsonElement = JsonObject(
    drafts.mapValues { (_, draft) ->
        record("text" to text(draft.text), "quotes" to JsonArray(draft.quotes.map(::JsonPrimitive)), "images" to encodeImages(draft.images))
    },
)

internal fun decodeDrafts(value: JsonElement): Map<String, Draft> = value.fields().mapValues {
    val saved = it.value.fields()
    Draft(saved["text"].text(), saved["quotes"].list().map { quote -> quote.text() }, decodeImages(saved["images"]))
}

private fun encodeImages(images: List<LocalImage>): JsonElement = JsonArray(
    images.map { record("id" to text(it.id), "size" to number(it.size.toLong()), "thumbnail" to text(it.thumbnail), "picture" to encodePicture(it.picture)) },
)

/** The way the computer writes it. */
private fun encodePicture(image: EntryImage): JsonElement = when (image) {
    is EntryImage.Here -> record(
        "image" to text(image.id),
        "width" to number(image.width.toLong()),
        "height" to number(image.height.toLong()),
        "bytes" to number(image.bytes),
    )
    is EntryImage.Coming -> record("width" to number(image.width?.toLong()), "height" to number(image.height?.toLong()))
    is EntryImage.Missing -> record("why" to text(image.why.wire))
}

private fun decodeImages(value: JsonElement?): List<LocalImage> = value.list().map {
    val saved = it.fields()
    val picture = decodeEntryImage(saved["picture"]) as? EntryImage.Here
    LocalImage(saved["id"].text(), saved["size"].count().toInt(), saved["thumbnail"].text(), picture ?: EntryImage.Here("", 0, 0, 0))
}

internal fun encodeConversation(conversation: Conversation): JsonElement = record(
    "gen" to text(conversation.gen),
    "rev" to number(conversation.rev),
    "more" to flag(conversation.more),
    "entries" to JsonArray(conversation.entries.map(::encodeEntry)),
)

internal fun decodeConversation(value: JsonElement): Conversation {
    val saved = value.fields()
    return Conversation(saved["gen"].text(), saved["rev"].count(), saved["more"].flag(), saved["entries"].list().map(::decodeEntry))
}

private fun encodeSession(session: Session): JsonElement = record(
    "id" to text(session.id),
    "record" to text(session.record),
    "title" to text(session.title),
    "agent" to text(session.agent),
    "folder" to text(session.folder),
    "project" to session.project?.let { record("path" to text(it.path), "name" to text(it.name)) },
    "branch" to text(session.branch),
    "state" to text(session.state.wire),
    "since" to number(session.since),
    "touched" to number(session.touched),
    "mode" to text(session.mode),
    "full_auto" to flag(session.fullAuto),
    "modes" to JsonArray(session.modes.map(::encodeMode)),
    "model" to text(session.model),
    "effort" to text(session.effort),
    "carry" to JsonArray(session.carry.map(::JsonPrimitive)),
    "can" to JsonArray(
        (listOfNotNull("steer".takeIf { session.canSteer }, session.fork.wire.ifEmpty { null }) + session.abilities.map { it.wire }).map(::JsonPrimitive),
    ),
    "queue" to JsonArray(session.queue.map(::encodeQueued)),
    "held" to flag(session.held),
    "muted" to flag(session.muted),
    "pinned" to flag(session.pinned),
    "unread" to flag(session.unread),
    "background" to flag(session.background),
    "pulls" to session.pulls?.let { record("count" to number(it.count), "state" to text(it.state?.wire)) },
)

private fun encodeMode(mode: PermissionMode): JsonElement =
    record("id" to text(mode.id), "name" to text(mode.name), "full_auto" to flag(mode.fullAuto))

private fun encodeQueued(queued: QueuedMessage): JsonElement =
    record("text" to text(queued.text), "sent" to text(queued.sent), "cut" to number(queued.cut), "images" to number(queued.images.toLong()))

private fun encodeEntry(entry: Entry): JsonElement = record(
    "id" to text(entry.id),
    "at" to number(entry.at),
    "rev" to number(entry.rev),
    "kind" to text(entry.kind.wire),
    "text" to text(entry.text),
    "cut" to number(entry.cut),
    "sent" to text(entry.sent),
    "tool" to entry.tool?.let {
        record(
            "title" to text(it.title),
            "result" to text(it.result),
            "state" to text(it.state.wire),
            "detail" to text(it.detail),
            "format" to text(it.format.wire),
            "cut" to number(it.cut),
            "file" to text(it.file),
        )
    },
    "took" to number(entry.took),
    "tokens" to entry.tokens?.let { record("input" to number(it.input), "output" to number(it.output)) },
    "ended" to number(entry.ended),
    "revert" to flag(true).takeIf { entry.canRevert },
    "images" to JsonArray(entry.images.map(::encodePicture)).takeIf { entry.images.isNotEmpty() },
)

internal fun record(vararg fields: Pair<String, JsonElement?>): JsonObject =
    JsonObject(fields.mapNotNull { (name, value) -> value?.let { name to it } }.toMap())

internal fun text(value: String?): JsonElement? = value?.let(::JsonPrimitive)

private fun number(value: Long?): JsonElement? = value?.let(::JsonPrimitive)

private fun flag(value: Boolean): JsonElement = JsonPrimitive(value)
