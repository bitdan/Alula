// What the computer says. How it is read is in Decoding.swift, what the app says is in Requests.swift.

public enum Access: String, Sendable {
    case read
    case operate
    case fullAuto = "full_auto"
}

public enum SessionState: String, Sendable {
    case asking
    case failed
    case preparing
    case running
    case done
    case idle
}

public struct PermissionMode: Equatable, Sendable {
    public var id: String
    public var name: String
    public var fullAuto: Bool
}

public struct Effort: Equatable, Sendable {
    public var id: String
    public var name: String
}

public struct Model: Equatable, Sendable {
    public var id: String
    public var name: String
    public var detail: String
    public var efforts: [Effort]
}

/// No models at all means that the agent has not said yet.
public struct ModelOptions: Equatable, Sendable {
    public var models: [Model]
    public var model: String?
    public var effort: String?
}

public struct Project: Equatable, Sendable {
    public var path: String
    public var name: String

    public init(path: String, name: String) {
        self.path = path
        self.name = name
    }
}

/// Folders in a folder. The top, with the home folder and the drives, has no `path`.
public struct Folders: Equatable, Sendable {
    public var path: String?
    public var parent: String?
    public var folders: [Project]
    public var more: Bool
}

public struct AgentOptions: Equatable, Sendable {
    public var id: String
    public var isMissing: Bool
    public var options: ModelOptions
    public var modes: [PermissionMode]
    public var mode: String
    /// What to do on the computer when it is missing. Empty when the computer does not say.
    public var help = ""
}

public struct StartOptions: Equatable, Sendable {
    public var projects: [Project]
    public var agents: [AgentOptions]
    public var agent: String
    /// False from an older computer, which would ignore the wish and start right in the project.
    public var canUseWorktree: Bool
    /// False from an older computer, which would send the words alone.
    public var canUseImages = false
    /// False from an older computer, which would send the words without the issue.
    public var canUseIssues = false
}

public struct QueuedMessage: Equatable, Sendable {
    public var text: String
    public var sent: String?
    public var cut: Int64?
    /// How many pictures it has.
    public var images = 0
}

public enum Decision: String, Sendable {
    case allow
    case allowRemember = "allow_remember"
    case deny
    case cancel
}

public enum Remember: String, Sendable {
    case session
    case always
}

public enum ChangeKind: String, Sendable {
    case add
    case update
    case delete
}

public struct FileChange: Equatable, Sendable {
    public var path: String
    public var change: ChangeKind
    public var diff: String
    public var cut: Int64?
}

/// What a session changed.
public struct Changes: Equatable, Sendable {
    /// The branch or commit that a worktree was compared with. Nil when these are the changes the session itself noted.
    public var base: String?
    public var files: [ChangedFile]
    public var more: Bool
}

public struct ChangedFile: Equatable, Hashable, Sendable {
    public var path: String
    /// Its name before, when it was renamed.
    public var from: String?
    public var change: ChangeKind
    /// Lines. Nil for what is not text.
    public var added: Int64?
    public var deleted: Int64?
    /// Perhaps changed by a command, or by another program.
    public var isGuess: Bool
    /// Not in the folder of the session, so it is listed but cannot be looked at.
    public var isOutside: Bool
}

/// Why there is nothing to read.
public enum Unseen: String, Sendable {
    case binary
    case large
    case unknown
    /// For what this version does not know.
    case other = ""
}

/// The text of a file or a diff. `cut` is the size of the whole, in bytes, when this is only its beginning.
public struct FileContent: Equatable, Sendable {
    public var path: String
    public var text: String
    public var cut: Int64?
    /// Not nil when there is no text.
    public var unseen: Unseen?
}

public struct PermissionRequest: Equatable, Sendable {
    public var kind: String
    public var path: String?
}

public struct QuestionOption: Equatable, Sendable {
    public var label: String
    public var description: String
}

public struct Question: Equatable, Sendable {
    public var header: String
    public var question: String
    public var options: [QuestionOption]
    public var multi: Bool
    public var other: Bool
}

/// `decisions` are the buttons to show, in this order. Empty for questions and for `CardContent.computer`.
public struct Card: Equatable, Sendable {
    public var id: String
    public var decisions: [Decision]
    public var remember: Remember?
    public var content: CardContent
}

public enum CardContent: Equatable, Sendable {
    case command(command: String, folder: String, reason: String)
    case files(reason: String, files: [FileChange])
    case permissions(reason: String, permissions: [PermissionRequest])
    case tool(name: String, detail: String)
    case delegation(title: String, text: String, folder: String, worktree: Bool, mode: String)
    /// The command that prepares a new worktree. `folder` is inside of that, `env` has items like `CI=1`.
    case setup(command: String, folder: String, repo: String, env: [String])
    case plan(text: String)
    case questions([Question])
    /// Can only be answered on the computer. Also stands for every kind this version does not know.
    case computer(text: String)
}

public struct Session: Equatable, Sendable {
    public var id: String
    public var record: String?
    public var title: String
    public var agent: String
    public var folder: String
    /// The repository or folder it belongs to. Nil from a computer too old to say.
    public var project: Project?
    public var branch: String?
    public var state: SessionState
    public var since: Int64?
    public var touched: Int64
    public var mode: String
    public var fullAuto: Bool
    public var modes: [PermissionMode]
    /// A name to show, empty when not known yet. Nil from a computer too old to change it from here.
    public var model: String?
    public var effort: String
    /// Agents that can take over with the history, as a new session.
    public var carry: [String]
    public var canSteer: Bool
    public var fork: ForkScope
    public var queue: [QueuedMessage]
    public var held: Bool
    public var cards: [Card]
    public var muted: Bool
    /// None from a computer too old to say.
    public var abilities: Set<Ability> = []
    public var pinned = false
    /// The user marked it on purpose, unlike `SessionState.done`.
    public var unread = false
    /// Something still runs in the background, and stops when this is archived or deleted.
    public var background = false
    /// Nil when it opened none, and from a computer too old to say.
    public var pulls: PullSummary?
    /// One line for lists. Nil when there is nothing to say beyond the `state`.
    public var brief: Brief?
}

/// What a session waits for, does, or said last, depending on its state. `step` of `steps` of a plan come together.
public struct Brief: Equatable, Sendable {
    public var text: String
    public var step: Int64?
    public var steps: Int64?
}

/// What is left for one agent, the least first.
public struct Quota: Equatable, Sendable {
    public var agent: String
    public var windows: [QuotaWindow]
}

/// `left` is in percent, `resets` in Unix milliseconds. The `name` is to show.
public struct QuotaWindow: Equatable, Sendable {
    public var name: String
    public var left: Int
    public var resets: Int64?
}

public enum PullState: String, Sendable {
    case open
    case draft
    case merged
    case closed
}

/// The pull requests of a session, taken together. No `state` while the computer has not found out.
public struct PullSummary: Equatable, Sendable {
    public var count: Int64
    public var state: PullState?
}

/// What is nil is not known yet. The `title` is written by others: only ever text.
public struct PullRequest: Equatable, Sendable {
    public var number: Int64
    public var repo: String
    public var url: String
    public var title: String?
    public var state: PullState?
    public var added: Int64?
    public var deleted: Int64?
}

/// The latest first.
public struct PullRequests: Equatable, Sendable {
    public var pulls: [PullRequest]
    public var more: Bool
}

/// How far a session is. `since` is in Unix milliseconds, `took` in milliseconds.
public struct SessionProgress: Equatable, Sendable {
    public var plan: [PlanStep]
    public var agents: [Subagent]
    /// Those that run come first.
    public var tasks: [BackgroundTask]
    public var more: Bool
}

public enum StepState: String, Sendable {
    case done
    case active
    case pending
}

public struct PlanStep: Equatable, Sendable {
    public var text: String
    public var state: StepState
}

public enum TaskState: String, Sendable {
    case running
    case done
    case failed
    case stopped
    /// The agent ended before it.
    case interrupted
    /// Ended, but nobody said how.
    case unknown
}

/// `took` is nil while it runs.
public struct Subagent: Equatable, Sendable {
    public var title: String
    public var state: TaskState
    public var since: Int64
    public var took: Int64?
}

/// A command the agent runs in the background. The `id` is good only until the computer restarts.
public struct BackgroundTask: Equatable, Sendable, Identifiable {
    public var id: String
    public var title: String
    public var state: TaskState
    public var since: Int64
    public var took: Int64?
    public var exit: Int64?
    public var error: String?
    /// Asked to stop, but not ended yet.
    public var isStopping = false
    /// Why it could not be stopped.
    public var stopError: String?
}

/// The command and the last part of what it wrote.
public struct TaskOutput: Equatable, Sendable {
    public var task: String
    /// Changes with everything below.
    public var mark: String
    /// Nil when it is not a command.
    public var command: String?
    public var isCommandCut = false
    public var output: String
    /// There was more before it.
    public var isCut = false
    public var isUnreadable = false
}

/// What can be done with a whole session right now.
public enum Ability: String, Sendable, CaseIterable {
    case forkAll = "fork_all"
    case pin
    case unread
    case rename
    case archive
    case delete
    case deleteForever = "delete_forever"
    case openPull = "open_pull"
    case revert
    case removeTree = "remove_tree"
}

/// Has no session id: `record` names it.
public struct ArchivedSession: Equatable, Sendable {
    public var record: String
    public var title: String
    public var agent: String
    public var folder: String
    public var project: Project?
    public var branch: String?
    public var touched: Int64
    public var abilities: Set<Ability>
}

public struct Archive: Equatable, Sendable {
    public var sessions: [ArchivedSession]
    public var more: Bool
}

public enum EntryKind: String, Sendable {
    case user
    case agent
    case plan
    case note
    case tool
    case error
}

public enum ToolState: String, Sendable {
    case running
    case ok
    case failed
}

public enum ToolFormat: String, Sendable {
    case output
    case diff
    case thinking
}

public struct ToolDetail: Equatable, Sendable {
    public var title: String
    public var result: String
    public var state: ToolState
    public var detail: String
    public var format: ToolFormat
    public var cut: Int64?
    /// The file that this step changed.
    public var file: String?
}

/// After which answers a session can be forked.
public enum ForkScope: String, Sendable {
    /// Not `none`, which would read like a missing value.
    case nowhere = ""
    case last = "fork_last"
    case any = "fork"
}

public struct Tokens: Equatable, Sendable {
    public var input: Int64
    public var output: Int64
}

public struct Entry: Equatable, Sendable {
    public var id: String
    public var at: Int64
    public var rev: Int64
    public var kind: EntryKind
    public var text: String
    public var cut: Int64?
    public var sent: String?
    public var tool: ToolDetail?
    public var took: Int64?
    public var tokens: Tokens?
    /// The last answer of a turn: when it was given in Unix milliseconds, 0 when not known.
    public var ended: Int64?
    /// The conversation can go back to before this question.
    public var canRevert = false
    /// Those of a question.
    public var images: [EntryImage] = []
}

public struct EntryAppend: Equatable, Sendable {
    public var id: String
    public var base: Int64
    public var rev: Int64
    public var text: String
    public var detail: String
    public var cut: Int64?
    public var detailCut: Int64?
}

public struct EntriesUpdate: Equatable, Sendable {
    public var gen: String
    public var rev: Int64
    public var reset: Bool
    public var more: Bool
    public var entries: [Entry]
    public var append: [EntryAppend]
}

public struct EarlierEntries: Equatable, Sendable {
    public var entries: [Entry]
    public var more: Bool
}

/// What became of a message.
public enum SentAs: String, Sendable {
    case sent
    case queued
    case held
    case steered
}

/// What the computer takes with one message.
public struct ImageLimits: Equatable, Sendable {
    public var count: Int64
    public var bytes: Int64
}

public struct ComputerInfo: Equatable, Sendable {
    public var name: String
    public var version: String
    public var platform: String
}

public struct Hello: Equatable, Sendable {
    public var `protocol`: Int64
    public var epoch: String
    public var access: Access
    public var computer: ComputerInfo
    /// Where the computer can be reached now. Nil when it does not say.
    public var addresses: [String]?
    /// Someone is using Alula on the computer.
    public var present: Bool
    /// Nil from a computer too old to take images.
    public var images: ImageLimits?
    public var sessions: [Session]
    /// False from a computer too old to list what is archived.
    public var canSeeArchive = false
    /// False from a computer too old to show changes and files.
    public var canSeeFiles = false
    /// False from a computer too old to show progress and pull requests.
    public var canSeeProgress = false
    /// False from a computer too old to open pull requests, go back and remove worktrees.
    public var canFinish = false
    /// Nil from a computer too old to send and take files.
    public var transfer: TransferLimits?
    public var accepted: Set<String> = []
    public var rejected: Set<String> = []
    public var batchLimit = 1
    public var protobufAppend = false
    public var zstd = false
}

public enum ErrorCode: String, Sendable {
    case badRequest = "bad_request"
    case unknownOp = "unknown_op"
    case unsupportedVersion = "unsupported_version"
    case notPaired = "not_paired"
    case pairFailed = "pair_failed"
    case forbidden
    case notFound = "not_found"
    case alreadyHandled = "already_handled"
    case imageMissing = "image_missing"
    case notPossible = "not_possible"
    case backgroundRunning = "background_running"
    case needsComputer = "needs_computer"
    case failed
}

/// `min` and `max` are the versions the computer supports, with `ErrorCode.unsupportedVersion`.
public struct RemoteError: Equatable, Sendable {
    public var code: ErrorCode
    public var min: Int64?
    public var max: Int64?
}

public enum ByeReason: String, Sendable {
    case quit
    case disabled
    case revoked
    case replaced
}

public enum Outcome: Equatable, Sendable {
    /// What is in it depends on the request, see the `decode…` functions.
    case success(JSONValue?)
    case failure(RemoteError)
}

public enum ComputerMessage: Equatable, Sendable {
    case response(id: String, outcome: Outcome)
    case sessions(changed: [Session], removed: [String])
    case entries(session: String, update: EntriesUpdate)
    /// All of it, in place of what was there.
    case progress(session: String, progress: SessionProgress)
    case accessChanged(Access)
    case presentChanged(Bool)
    case addressesChanged([String])
    /// Those that changed, each of them whole.
    case transfers([TransferItem])
    /// The reason is nil when this version does not know it.
    case bye(ByeReason?)
    /// To be ignored.
    case unknown
}
