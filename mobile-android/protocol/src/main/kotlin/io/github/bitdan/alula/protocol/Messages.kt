package io.github.bitdan.alula.protocol

import kotlinx.serialization.json.JsonElement

// What the computer says. How it is read is in Decoding.kt, what the app says is in Requests.kt.

/** A value with a fixed name in the protocol. */
public interface Wire {
    public val wire: String
}

public enum class Access(override val wire: String) : Wire { Read("read"), Operate("operate"), FullAuto("full_auto") }

public enum class SessionState(override val wire: String) : Wire {
    Asking("asking"),
    Failed("failed"),
    Preparing("preparing"),
    Running("running"),
    Done("done"),
    Idle("idle"),
}

public data class PermissionMode(val id: String, val name: String, val fullAuto: Boolean)

public data class Effort(val id: String, val name: String)

public data class Model(val id: String, val name: String, val detail: String, val efforts: List<Effort>)

/** No models at all means that the agent has not said yet. */
public data class ModelOptions(val models: List<Model>, val model: String?, val effort: String?)

public data class Project(val path: String, val name: String)

/** Folders in a folder. The top, with the home folder and the drives, has no [path]. */
public data class Folders(val path: String?, val parent: String?, val folders: List<Project>, val more: Boolean)

public data class AgentOptions(
    val id: String,
    val isMissing: Boolean,
    val options: ModelOptions,
    val modes: List<PermissionMode>,
    val mode: String,
    /** What to do on the computer when it is missing. Empty when the computer does not say. */
    val help: String = "",
)

public data class StartOptions(
    val projects: List<Project>,
    val agents: List<AgentOptions>,
    val agent: String,
    /** False from an older computer, which would ignore the wish and start right in the project. */
    val canUseWorktree: Boolean,
    /** False from an older computer, which would send the words alone. */
    val canUseImages: Boolean = false,
    /** False from an older computer, which would send the words without the issue. */
    val canUseIssues: Boolean = false,
)

/** [images]: how many pictures it has. */
public data class QueuedMessage(val text: String, val sent: String?, val cut: Long?, val images: Int = 0)

public enum class Decision(override val wire: String) : Wire {
    Allow("allow"),
    AllowRemember("allow_remember"),
    Deny("deny"),
    Cancel("cancel"),
}

public enum class Remember(override val wire: String) : Wire { Session("session"), Always("always") }

public enum class ChangeKind(override val wire: String) : Wire { Add("add"), Update("update"), Delete("delete") }

public data class FileChange(val path: String, val change: ChangeKind, val diff: String, val cut: Long?)

/** What a session changed. */
public data class Changes(
    /** The branch or commit that a worktree was compared with. Null when these are the changes the session itself noted. */
    val base: String?,
    val files: List<ChangedFile>,
    val more: Boolean,
)

public data class ChangedFile(
    val path: String,
    /** Its name before, when it was renamed. */
    val from: String?,
    val change: ChangeKind,
    /** Lines. Null for what is not text. */
    val added: Long?,
    val deleted: Long?,
    /** Perhaps changed by a command, or by another program. */
    val isGuess: Boolean,
    /** Not in the folder of the session, so it is listed but cannot be looked at. */
    val isOutside: Boolean,
)

/** Why there is nothing to read. */
public enum class Unseen(override val wire: String) : Wire {
    Binary("binary"),
    Large("large"),
    Unknown("unknown"),

    /** For what this version does not know. */
    Other(""),
}

/** The text of a file or a diff. [cut] is the size of the whole, in bytes, when this is only its beginning. */
public data class FileContent(
    val path: String,
    val text: String,
    val cut: Long?,
    /** Not null when there is no text. */
    val unseen: Unseen?,
)

public data class PermissionRequest(val kind: String, val path: String?)

public data class QuestionOption(val label: String, val description: String)

public data class Question(
    val header: String,
    val question: String,
    val options: List<QuestionOption>,
    val multi: Boolean,
    val other: Boolean,
)

/** [decisions] are the buttons to show, in this order. Empty for questions and for [CardContent.Computer]. */
public data class Card(val id: String, val decisions: List<Decision>, val remember: Remember?, val content: CardContent)

public sealed interface CardContent {
    public data class Command(val command: String, val folder: String, val reason: String) : CardContent

    public data class Files(val reason: String, val files: List<FileChange>) : CardContent

    public data class Permissions(val reason: String, val permissions: List<PermissionRequest>) : CardContent

    public data class Tool(val name: String, val detail: String) : CardContent

    public data class Delegation(
        val title: String,
        val text: String,
        val folder: String,
        val worktree: Boolean,
        val mode: String,
    ) : CardContent

    /** The command that prepares a new worktree. [folder] is inside of that, [env] has items like `CI=1`. */
    public data class Setup(val command: String, val folder: String, val repo: String, val env: List<String>) : CardContent

    public data class Plan(val text: String) : CardContent

    public data class Questions(val questions: List<Question>) : CardContent

    /** Can only be answered on the computer. Also stands for every kind this version does not know. */
    public data class Computer(val text: String) : CardContent
}

public data class Session(
    val id: String,
    val record: String?,
    val title: String,
    val agent: String,
    val folder: String,
    /** The repository or folder it belongs to. Null from a computer too old to say. */
    val project: Project?,
    val branch: String?,
    val state: SessionState,
    val since: Long?,
    val touched: Long,
    val mode: String,
    val fullAuto: Boolean,
    val modes: List<PermissionMode>,
    /** A name to show, empty when not known yet. Null from a computer too old to change it from here. */
    val model: String?,
    val effort: String,
    /** Agents that can take over with the history, as a new session. */
    val carry: List<String>,
    val canSteer: Boolean,
    val fork: ForkScope,
    val queue: List<QueuedMessage>,
    val held: Boolean,
    val cards: List<Card>,
    val muted: Boolean,
    /** None from a computer too old to say. */
    val abilities: Set<Ability> = emptySet(),
    val pinned: Boolean = false,
    /** The user marked it on purpose, unlike [SessionState.Done]. */
    val unread: Boolean = false,
    /** Something still runs in the background, and stops when this is archived or deleted. */
    val background: Boolean = false,
    /** Null when it opened none, and from a computer too old to say. */
    val pulls: PullSummary? = null,
    /** One line for lists. Null when there is nothing to say beyond the [state]. */
    val brief: Brief? = null,
)

/** What a session waits for, does, or said last, depending on its state. [step] of [steps] of a plan come together. */
public data class Brief(val text: String, val step: Long? = null, val steps: Long? = null)

/** What is left for one agent, the least first. */
public data class Quota(val agent: String, val windows: List<QuotaWindow>)

/** [left] is in percent, [resets] in Unix milliseconds. The [name] is to show. */
public data class QuotaWindow(val name: String, val left: Int, val resets: Long?)

public enum class PullState(override val wire: String) : Wire { Open("open"), Draft("draft"), Merged("merged"), Closed("closed") }

/** The pull requests of a session, taken together. No [state] while the computer has not found out. */
public data class PullSummary(val count: Long, val state: PullState?)

/** What is null is not known yet. The [title] is written by others: only ever text. */
public data class PullRequest(
    val number: Long,
    val repo: String,
    val url: String,
    val title: String?,
    val state: PullState?,
    val added: Long?,
    val deleted: Long?,
)

/** The latest first. */
public data class PullRequests(val pulls: List<PullRequest>, val more: Boolean)

/** How far a session is. `since` is in Unix milliseconds, `took` in milliseconds. */
public data class SessionProgress(
    val plan: List<PlanStep>,
    val agents: List<Subagent>,
    /** Those that run come first. */
    val tasks: List<BackgroundTask>,
    val more: Boolean,
)

public enum class StepState(override val wire: String) : Wire { Done("done"), Active("active"), Pending("pending") }

public data class PlanStep(val text: String, val state: StepState)

public enum class TaskState(override val wire: String) : Wire {
    Running("running"),
    Done("done"),
    Failed("failed"),
    Stopped("stopped"),

    /** The agent ended before it. */
    Interrupted("interrupted"),

    /** Ended, but nobody said how. */
    Unknown("unknown"),
}

/** [took] is null while it runs. */
public data class Subagent(val title: String, val state: TaskState, val since: Long, val took: Long?)

/** A command the agent runs in the background. The [id] is good only until the computer restarts. */
public data class BackgroundTask(
    val id: String,
    val title: String,
    val state: TaskState,
    val since: Long,
    val took: Long?,
    val exit: Long?,
    val error: String?,
    /** Asked to stop, but not ended yet. */
    val isStopping: Boolean,
    /** Why it could not be stopped. */
    val stopError: String?,
)

/** The command and the last part of what it wrote. */
public data class TaskOutput(
    val task: String,
    /** Changes with everything below. */
    val mark: String,
    /** Null when it is not a command. */
    val command: String?,
    val isCommandCut: Boolean,
    val output: String,
    /** There was more before it. */
    val isCut: Boolean,
    val isUnreadable: Boolean,
)

/** What can be done with a whole session right now. */
public enum class Ability(override val wire: String) : Wire {
    ForkAll("fork_all"),
    Pin("pin"),
    Unread("unread"),
    Rename("rename"),
    Archive("archive"),
    Delete("delete"),
    DeleteForever("delete_forever"),
    OpenPull("open_pull"),
    Revert("revert"),
    RemoveTree("remove_tree"),
}

/** Has no session id: [record] names it. */
public data class ArchivedSession(
    val record: String,
    val title: String,
    val agent: String,
    val folder: String,
    val project: Project?,
    val branch: String?,
    val touched: Long,
    val abilities: Set<Ability>,
)

public data class Archive(val sessions: List<ArchivedSession>, val more: Boolean)

/** After which answers a session can be forked. */
public enum class ForkScope(override val wire: String) : Wire { None(""), Last("fork_last"), Any("fork") }

public enum class EntryKind(override val wire: String) : Wire {
    User("user"),
    Agent("agent"),
    Plan("plan"),
    Note("note"),
    Tool("tool"),
    Error("error"),
}

public enum class ToolState(override val wire: String) : Wire { Running("running"), Ok("ok"), Failed("failed") }

public enum class ToolFormat(override val wire: String) : Wire { Output("output"), Diff("diff"), Thinking("thinking") }

public data class ToolDetail(
    val title: String,
    val result: String,
    val state: ToolState,
    val detail: String,
    val format: ToolFormat,
    val cut: Long?,
    /** The file that this step changed. */
    val file: String? = null,
)

public data class Tokens(val input: Long, val output: Long)

public data class Entry(
    val id: String,
    val at: Long,
    val rev: Long,
    val kind: EntryKind,
    val text: String,
    val cut: Long?,
    val sent: String?,
    val tool: ToolDetail?,
    val took: Long?,
    val tokens: Tokens?,
    /** The last answer of a turn: when it was given in Unix milliseconds, 0 when not known. */
    val ended: Long? = null,
    /** The conversation can go back to before this question. */
    val canRevert: Boolean = false,
    /** Those of a question. */
    val images: List<EntryImage> = emptyList(),
)

public data class EntryAppend(
    val id: String,
    val base: Long,
    val rev: Long,
    val text: String,
    val detail: String,
    val cut: Long?,
    val detailCut: Long?,
)

public data class EntriesUpdate(
    val gen: String,
    val rev: Long,
    val reset: Boolean,
    val more: Boolean,
    val entries: List<Entry>,
    val append: List<EntryAppend>,
)

public data class EarlierEntries(val entries: List<Entry>, val more: Boolean)

/** What became of a message. */
public enum class SentAs(override val wire: String) : Wire { Sent("sent"), Queued("queued"), Held("held"), Steered("steered") }

/** What the computer takes with one message. */
public data class ImageLimits(val count: Long, val bytes: Long)

public data class ComputerInfo(val name: String, val version: String, val platform: String)

public data class Hello(
    val protocol: Long,
    val epoch: String,
    val access: Access,
    val computer: ComputerInfo,
    /** Where the computer can be reached now. Null when it does not say. */
    val addresses: List<String>?,
    /** Someone is using Alula on the computer. */
    val present: Boolean,
    /** Null from a computer too old to take images. */
    val images: ImageLimits?,
    val sessions: List<Session>,
    /** False from a computer too old to list what is archived. */
    val canSeeArchive: Boolean = false,
    /** False from a computer too old to show changes and files. */
    val canSeeFiles: Boolean = false,
    /** False from a computer too old to show progress and pull requests. */
    val canSeeProgress: Boolean = false,
    /** False from a computer too old to open pull requests, go back and remove worktrees. */
    val canFinish: Boolean = false,
    /** Null from a computer too old to send and take files. */
    val transfer: TransferLimits? = null,
    val accepted: Set<String> = emptySet(),
    val rejected: Set<String> = emptySet(),
    val batchLimit: Int = 1,
    val protobufAppend: Boolean = false,
    val zstd: Boolean = false,
)

public enum class ErrorCode(override val wire: String) : Wire {
    BadRequest("bad_request"),
    UnknownOp("unknown_op"),
    UnsupportedVersion("unsupported_version"),
    NotPaired("not_paired"),
    PairFailed("pair_failed"),
    Forbidden("forbidden"),
    NotFound("not_found"),
    AlreadyHandled("already_handled"),
    ImageMissing("image_missing"),
    NotPossible("not_possible"),
    BackgroundRunning("background_running"),
    NeedsComputer("needs_computer"),
    Failed("failed"),
}

/** [min] and [max] are the versions the computer supports, with [ErrorCode.UnsupportedVersion]. */
public data class RemoteError(val code: ErrorCode, val min: Long?, val max: Long?)

public enum class ByeReason(override val wire: String) : Wire {
    Quit("quit"),
    Disabled("disabled"),
    Revoked("revoked"),
    Replaced("replaced"),
}

public sealed interface Outcome {
    /** What is in [data] depends on the request, see the `decode…` functions. */
    public data class Success(val data: JsonElement?) : Outcome

    public data class Failure(val error: RemoteError) : Outcome
}

public sealed interface ComputerMessage {
    public data class Response(val id: String, val outcome: Outcome) : ComputerMessage

    public data class Sessions(val changed: List<Session>, val removed: List<String>) : ComputerMessage

    public data class Entries(val session: String, val update: EntriesUpdate) : ComputerMessage

    /** All of it, in place of what was there. */
    public data class Progress(val session: String, val progress: SessionProgress) : ComputerMessage

    public data class AccessChanged(val access: Access) : ComputerMessage

    public data class PresentChanged(val present: Boolean) : ComputerMessage

    public data class AddressesChanged(val addresses: List<String>) : ComputerMessage

    /** Those that changed, each of them whole. */
    public data class Transfers(val items: List<TransferItem>) : ComputerMessage

    /** The reason is null when this version does not know it. */
    public data class Bye(val reason: ByeReason?) : ComputerMessage

    /** To be ignored. */
    public data object Unknown : ComputerMessage
}
