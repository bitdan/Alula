package io.github.bitdan.alula.protocol

import java.util.Base64
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

// What the app says. What a request has no value for is left out, never sent as null.

public enum class Platform(override val wire: String) : Wire { Android("android"), Ios("ios") }

/** When a message goes out while the agent is answering: after the turn, or into it. */
public enum class Delivery(override val wire: String) : Wire { Queue("queue"), Now("now") }

/** What the app already has of a conversation. */
public data class KnownEntries(val gen: String, val rev: Long)

public data class QuestionAnswer(val options: List<Int>, val text: String)

public sealed interface CardAnswer {
    /** [feedback] is only for turning down a plan. */
    public data class Decide(val decision: Decision, val feedback: String? = null) : CardAnswer

    public data class Answer(val answers: List<QuestionAnswer>) : CardAnswer

    public data object Skip : CardAnswer
}

public sealed interface RemoteOperation {
    /** Not a data class, so that the secret does not end up in a log. */
    public class Pair(public val secret: String, public val name: String, public val platform: Platform) : RemoteOperation

    /** [address] is the one that led to the computer, which cannot always tell. [transfer]: this app can send and take files. */
    public data class Hello(val protocol: Int, val app: String, val address: String, val transfer: Boolean = false) : RemoteOperation

    public data class Ping(val background: Boolean = false) : RemoteOperation

    /** [progress]: also how far it is, until it is closed. */
    public data class SessionOpen(val session: String, val known: KnownEntries? = null, val progress: Boolean = false) : RemoteOperation

    public data class SessionClose(val session: String) : RemoteOperation

    public data class SessionBefore(val session: String, val gen: String, val before: String) : RemoteOperation

    public data class EntryGet(val session: String, val gen: String, val entry: String) : RemoteOperation

    /** [data] starts at byte [at] of an image of [size] bytes. */
    public class ImagePut(public val image: String, public val size: Int, public val at: Int, public val data: ByteArray) : RemoteOperation

    public data class MessageSend(
        val session: String,
        val text: String,
        val delivery: Delivery,
        val images: List<String> = emptyList(),
    ) : RemoteOperation

    public data class TurnStop(val session: String) : RemoteOperation

    public data class QueueNext(val session: String) : RemoteOperation

    public data class AnswerCard(val session: String, val card: String, val answer: CardAnswer) : RemoteOperation

    public data class ModeSet(val session: String, val mode: String) : RemoteOperation

    public data class SessionOptions(val session: String) : RemoteOperation

    /** What is null stays as it is. */
    public data class ModelSet(val session: String, val model: String? = null, val effort: String? = null) : RemoteOperation

    public data object StartOptions : RemoteOperation

    public data class FolderList(val path: String? = null) : RemoteOperation

    /** Without a [repo] that of the user, and without words to [search] for the latest. */
    public data class IssueList(val project: String, val repo: String? = null, val search: String? = null) : RemoteOperation

    /** [issue] is a number, `#7` or a link. */
    public data class IssueGet(val project: String, val repo: String?, val issue: String) : RemoteOperation

    public data class ChangesList(val session: String) : RemoteOperation

    /** [path] as it was listed. */
    public data class ChangesDiff(val session: String, val path: String) : RemoteOperation

    /** [path] starts at the folder of the session, or is a full one inside of it. */
    public data class FileRead(val session: String, val path: String) : RemoteOperation

    /** [mark] is that of the output that is already here. */
    public data class TaskOutputGet(val session: String, val task: String, val mark: String? = null) : RemoteOperation

    /** Only this background task. The answer goes on. */
    public data class TaskStop(val session: String, val task: String) : RemoteOperation

    public data class PullList(val session: String) : RemoteOperation

    /** Whether a pull request can be opened, and what it would be. Changes nothing. */
    public data class PullReady(val session: String) : RemoteOperation

    /** Has an agent write the title and the description. */
    public data class PullWrite(val session: String, val mark: String) : RemoteOperation

    /** Pushes the branch and opens the pull request, if it is still what [mark] names. */
    public data class PullCreate(
        val session: String,
        val mark: String,
        val title: String,
        val body: String,
        val base: String,
        val draft: Boolean,
    ) : RemoteOperation

    public data class PullChecks(val session: String, val url: String) : RemoteOperation

    /** Prepares what would be sent to the agent. */
    public data class PullHand(val session: String, val mark: String, val what: HandOverKind) : RemoteOperation

    /** Sends what was prepared, as it was shown. */
    public data class PullSend(val session: String, val hand: String) : RemoteOperation

    /** Takes back the question [entry] and all that came after it. Files stay as they are. */
    public data class SessionRevert(val session: String, val gen: String, val entry: String) : RemoteOperation

    /** What would be lost with the worktree. Changes nothing. */
    public data class TreeCheck(val session: String) : RemoteOperation

    public data class TreeRemove(val session: String, val mark: String, val deletesBranch: Boolean) : RemoteOperation

    /** What is null is as usual on the computer. */
    public data class SessionStart(
        val project: String,
        val agent: String,
        val text: String,
        val model: String? = null,
        val effort: String? = null,
        val mode: String? = null,
        val worktree: Boolean = false,
        val images: List<String> = emptyList(),
        /** Only together with [worktree]. */
        val issue: StartIssue? = null,
        val reuse: String? = null,
    ) : RemoteOperation

    public data class SessionCarry(val session: String, val agent: String) : RemoteOperation

    /** [entry] is the last answer of a turn. Without it and [gen] it is the whole session. */
    public data class SessionFork(val session: String, val gen: String? = null, val entry: String? = null) : RemoteOperation

    public data class SessionPin(val session: String, val pinned: Boolean) : RemoteOperation

    public data class SessionUnread(val session: String, val unread: Boolean) : RemoteOperation

    /** An empty [name] brings back the title it had by itself. */
    public data class SessionRename(val session: String, val name: String) : RemoteOperation

    /** [warned]: the user knows that background tasks stop. */
    public data class SessionArchive(val session: String, val warned: Boolean) : RemoteOperation

    /** [forever]: also what the agent keeps of it. [warned]: as in [SessionArchive]. */
    public data class SessionDelete(val session: String, val forever: Boolean, val warned: Boolean) : RemoteOperation

    public data object ArchiveList : RemoteOperation

    public data class ArchivePreview(val record: String) : RemoteOperation

    public class DesktopUpdate(public val action: String, public val target: String) : RemoteOperation
    public class Schedule(public val action: String, public val id: String?, public val plan: SchedulePlan?) : RemoteOperation

    public data object QuotaGet : RemoteOperation

    public data class ArchiveRestore(val record: String) : RemoteOperation

    public data class ArchiveDelete(val record: String, val forever: Boolean) : RemoteOperation

    public data class SessionSeen(val session: String) : RemoteOperation

    public data class SessionMute(val session: String, val muted: Boolean) : RemoteOperation

    /** The latest ones, or those before the item [before]. */
    public data class TransferList(val peer: TransferPlace? = null, val before: String? = null) : RemoteOperation

    public data class TransferText(val item: String, val to: TransferPlace, val text: String, val replyTo: String? = null) : RemoteOperation

    /** Asks whether a file is wanted. */
    public data class TransferOffer(
        val item: String,
        val to: TransferPlace,
        val name: String,
        val size: Long,
        val sha256: String,
        val asFile: Boolean = false,
    ) : RemoteOperation

    public data class TransferCancel(val item: String) : RemoteOperation

    /** This device has it, or with [why] could not take it. */
    public data class TransferFinish(val item: String, val why: TransferLoss? = null) : RemoteOperation

    /** Only on a connection for files, like [TransferGet]. The content follows the answer. */
    public data class TransferPut(val item: String) : RemoteOperation

    /** The answer is followed by the content from byte [at] on. */
    public data class TransferGet(val item: String, val at: Long) : RemoteOperation

    /** Only on a connection for pictures. [entry] has to list the picture [image]. The content follows the answer. */
    public data class MediaGet(val session: String, val gen: String, val entry: String, val image: String, val size: PictureSize) : RemoteOperation
}

/** The JSON of one request. Sending it again needs the same [id]. */
public fun encodeRequest(id: String, operation: RemoteOperation): ByteArray {
    val (op, args) = describe(operation)
    return record("t" to text("req"), "id" to text(id), "op" to text(op), "args" to args).toString().toByteArray()
}

private fun describe(operation: RemoteOperation): kotlin.Pair<String, JsonObject> = with(operation) {
    when (this) {
        is RemoteOperation.Pair -> "pair" to record("secret" to text(secret), "name" to text(name), "platform" to text(platform.wire))
        is RemoteOperation.Hello -> "hello" to record(
            "protocol" to number(protocol), "app" to text(app), "address" to text(address),
            "transfer" to trueOrLeftOut(transfer),
            "capabilities" to record(
                RemoteWire.BATCH_CAPABILITY to number(RemoteWire.BATCH_LIMIT),
                RemoteWire.APPEND_CAPABILITY to trueOrLeftOut(true),
                RemoteWire.ZSTD_CAPABILITY to trueOrLeftOut(true),
            ),
        )
        is RemoteOperation.Ping -> "ping" to record("background" to trueOrLeftOut(background))
        is RemoteOperation.SessionOpen ->
            "session.open" to record("session" to text(session), "gen" to text(known?.gen), "rev" to number(known?.rev), "progress" to trueOrLeftOut(progress))
        is RemoteOperation.SessionClose -> "session.close" to record("session" to text(session))
        is RemoteOperation.SessionBefore -> "session.before" to record("session" to text(session), "gen" to text(gen), "before" to text(before))
        is RemoteOperation.EntryGet -> "entry.get" to record("session" to text(session), "gen" to text(gen), "entry" to text(entry))
        is RemoteOperation.ImagePut -> "image.put" to record(
            "image" to text(image),
            "size" to number(size),
            "at" to number(at),
            "data" to text(Base64.getEncoder().encodeToString(data)),
        )
        is RemoteOperation.MessageSend -> "message.send" to record(
            "session" to text(session),
            "text" to text(text),
            "when" to text(delivery.wire),
            "images" to idsOrLeftOut(images),
        )
        is RemoteOperation.TurnStop -> "turn.stop" to record("session" to text(session))
        is RemoteOperation.QueueNext -> "queue.next" to record("session" to text(session))
        is RemoteOperation.AnswerCard ->
            "card.answer" to record("session" to text(session), "card" to text(card), "answer" to describeAnswer(answer))
        is RemoteOperation.ModeSet -> "mode.set" to record("session" to text(session), "mode" to text(mode))
        is RemoteOperation.SessionOptions -> "session.options" to record("session" to text(session))
        is RemoteOperation.ModelSet -> "model.set" to record("session" to text(session), "model" to text(model), "effort" to text(effort))
        is RemoteOperation.StartOptions -> "start.options" to record()
        is RemoteOperation.FolderList -> "folder.list" to record("path" to text(path))
        is RemoteOperation.IssueList -> "issue.list" to record("project" to text(project), "repo" to text(repo), "search" to text(search))
        is RemoteOperation.IssueGet -> "issue.get" to record("project" to text(project), "repo" to text(repo), "issue" to text(issue))
        is RemoteOperation.ChangesList -> "changes.list" to record("session" to text(session))
        is RemoteOperation.ChangesDiff -> "changes.diff" to record("session" to text(session), "path" to text(path))
        is RemoteOperation.FileRead -> "file.read" to record("session" to text(session), "path" to text(path))
        is RemoteOperation.TaskOutputGet -> "task.output" to record("session" to text(session), "task" to text(task), "mark" to text(mark))
        is RemoteOperation.TaskStop -> "task.stop" to record("session" to text(session), "task" to text(task))
        is RemoteOperation.PullList -> "pull.list" to record("session" to text(session))
        is RemoteOperation.PullReady -> "pull.ready" to record("session" to text(session))
        is RemoteOperation.PullWrite -> "pull.write" to record("session" to text(session), "mark" to text(mark))
        is RemoteOperation.PullCreate -> "pull.create" to record(
            "session" to text(session),
            "mark" to text(mark),
            "title" to text(title),
            "body" to text(body),
            "base" to text(base),
            "draft" to JsonPrimitive(draft),
        )
        is RemoteOperation.PullChecks -> "pull.checks" to record("session" to text(session), "url" to text(url))
        is RemoteOperation.PullHand -> "pull.hand" to record("session" to text(session), "mark" to text(mark), "what" to text(what.wire))
        is RemoteOperation.PullSend -> "pull.send" to record("session" to text(session), "hand" to text(hand))
        is RemoteOperation.SessionRevert -> "session.revert" to record("session" to text(session), "gen" to text(gen), "entry" to text(entry))
        is RemoteOperation.TreeCheck -> "tree.check" to record("session" to text(session))
        is RemoteOperation.TreeRemove ->
            "tree.remove" to record("session" to text(session), "mark" to text(mark), "delete_branch" to JsonPrimitive(deletesBranch))
        is RemoteOperation.SessionStart -> "session.start" to record(
            "project" to text(project),
            "agent" to text(agent),
            "text" to text(text),
            "model" to text(model),
            "effort" to text(effort),
            "mode" to text(mode),
            "worktree" to trueOrLeftOut(worktree),
            "reuse" to text(reuse),
            "images" to idsOrLeftOut(images),
            "issue" to issue?.let { record("mark" to text(it.mark), "branch" to text(it.branch)) },
        )
        is RemoteOperation.SessionCarry -> "session.carry" to record("session" to text(session), "agent" to text(agent))
        is RemoteOperation.SessionFork -> "session.fork" to record("session" to text(session), "gen" to text(gen), "entry" to text(entry))
        is RemoteOperation.SessionPin -> "session.pin" to record("session" to text(session), "pinned" to JsonPrimitive(pinned))
        is RemoteOperation.SessionUnread -> "session.unread" to record("session" to text(session), "unread" to JsonPrimitive(unread))
        is RemoteOperation.SessionRename -> "session.rename" to record("session" to text(session), "name" to text(name))
        is RemoteOperation.SessionArchive -> "session.archive" to record("session" to text(session), "warned" to JsonPrimitive(warned))
        is RemoteOperation.SessionDelete ->
            "session.delete" to record("session" to text(session), "forever" to JsonPrimitive(forever), "warned" to JsonPrimitive(warned))
        is RemoteOperation.ArchiveList -> "archive.list" to record()
        is RemoteOperation.ArchivePreview -> "archive.preview" to record("record" to text(record))
        is RemoteOperation.DesktopUpdate -> "desktop.update" to record("action" to text(action), "target" to text(target))
        is RemoteOperation.Schedule -> "schedule.manage" to record(
            "action" to text(action), "id" to text(id),
            "name" to text(plan?.name),
            "prompt" to text(plan?.prompt),
            "project" to text(plan?.project),
            "agent" to text(plan?.agent),
            "mode" to text(plan?.mode),
            "model" to text(plan?.model),
            "effort" to text(plan?.effort),
            "time" to text(plan?.time),
            "repeat" to text(plan?.repeat),
        )
        is RemoteOperation.QuotaGet -> "quota.get" to record()
        is RemoteOperation.ArchiveRestore -> "archive.restore" to record("record" to text(record))
        is RemoteOperation.ArchiveDelete -> "archive.delete" to record("record" to text(record), "forever" to JsonPrimitive(forever))
        is RemoteOperation.SessionSeen -> "session.seen" to record("session" to text(session))
        is RemoteOperation.SessionMute -> "session.mute" to record("session" to text(session), "muted" to JsonPrimitive(muted))
        is RemoteOperation.TransferList -> wireRequest()
        is RemoteOperation.TransferText -> wireRequest()
        is RemoteOperation.TransferOffer -> wireRequest()
        is RemoteOperation.TransferCancel -> wireRequest()
        is RemoteOperation.TransferFinish -> wireRequest()
        is RemoteOperation.TransferPut -> wireRequest()
        is RemoteOperation.TransferGet -> wireRequest()
        is RemoteOperation.MediaGet -> "media.get" to record(
            "session" to text(session),
            "gen" to text(gen),
            "entry" to text(entry),
            "image" to text(image),
            "size" to text(size.wire),
        )
    }
}

internal fun describePlace(place: TransferPlace): JsonObject = when (place) {
    TransferPlace.Me -> record("kind" to text("me"))
    TransferPlace.Computer -> record("kind" to text("computer"))
    is TransferPlace.Device -> record("kind" to text("device"), "device" to text(place.id))
}

private fun describeAnswer(answer: CardAnswer): JsonObject = when (answer) {
    is CardAnswer.Decide -> record("decision" to text(answer.decision.wire), "feedback" to text(answer.feedback))
    is CardAnswer.Answer -> record(
        "answers" to JsonArray(
            answer.answers.map { record("options" to JsonArray(it.options.map(::JsonPrimitive)), "text" to text(it.text)) },
        ),
    )
    is CardAnswer.Skip -> record("skip" to JsonPrimitive(true))
}

internal fun record(vararg fields: kotlin.Pair<String, JsonElement?>): JsonObject =
    JsonObject(fields.mapNotNull { (name, value) -> value?.let { name to it } }.toMap())

internal fun text(value: String?): JsonElement? = value?.let(::JsonPrimitive)

internal fun number(value: Number?): JsonElement? = value?.let(::JsonPrimitive)

private fun idsOrLeftOut(ids: List<String>): JsonElement? = if (ids.isEmpty()) null else JsonArray(ids.map(::JsonPrimitive))

internal fun trueOrLeftOut(value: Boolean): JsonElement? = if (value) JsonPrimitive(true) else null
