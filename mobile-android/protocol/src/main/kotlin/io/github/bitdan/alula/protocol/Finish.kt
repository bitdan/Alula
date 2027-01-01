package io.github.bitdan.alula.protocol

import kotlinx.serialization.json.JsonElement

// Finishing a session: opening a pull request, handing its checks to the agent, removing its worktree.
// What comes from GitHub, from Git and from other people is only ever text.

/** Why something was not done, mostly for the user to sort out. */
public enum class StopReason(override val wire: String) : Wire {
    NoRepo("no_repo"),
    Detached("detached"),
    OnDefault("on_default"),
    Nothing("nothing"),
    Exists("exists"),
    NoRemote("no_remote"),
    NotGitHub("not_github"),
    BadBase("bad_base"),
    NoTitle("no_title"),
    Changed("changed"),
    Push("push"),
    Create("create"),
    Write("write"),
    Git("git"),
    GhMissing("gh_missing"),
    GhSignIn("gh_sign_in"),
    GhTimeout("gh_timeout"),
    GhNotFound("gh_not_found"),
    Gh("gh"),
    Elsewhere("elsewhere"),
    Locked("locked"),
    Main("main"),
    Open("open"),
    Busy("busy"),
    Trash("trash"),
    LeftRecord("left_record"),
    LeftBranch("left_branch"),
    NoGitHub("no_github"),
    IssuesOff("issues_off"),
    BadIssue("bad_issue"),
    OtherRepo("other_repo"),
    IsPull("is_pull"),
    BadBranch("bad_branch"),
    Offline("offline"),

    /** For what this version does not know. */
    Other(""),
    ;

    /** The worktree is gone all the same. */
    public val isRemoved: Boolean get() = this == LeftRecord || this == LeftBranch
}

public data class Stop(
    val why: StopReason,
    /** The reason as the computer names it. */
    val code: String,
    val name: String? = null,
    val count: Long? = null,
    /** Already open for this branch. */
    val pull: PullRequest? = null,
    /** What Git, `gh` or the system said. */
    val detail: String? = null,
)

/** What a new pull request would be. [mark] names what was seen, so that nothing else is pushed. */
public data class PullReady(
    val mark: String,
    val repo: String,
    val remote: String,
    val branch: String,
    val base: String,
    /** The first lines, the oldest first. */
    val commits: List<String>,
    /** Null when the computer cannot count them. */
    val total: Long?,
    /** Files that are not committed, and so stay behind. */
    val dirty: Long,
    val title: String,
    val body: String,
)

public data class PullWords(val title: String, val body: String)

public enum class CheckState(override val wire: String) : Wire {
    Failed("failed"),
    Running("running"),
    Cancelled("cancelled"),
    Passed("passed"),
    Skipped("skipped"),
}

public data class Check(val name: String, val state: CheckState, val url: String?)

public enum class Opinion(override val wire: String) : Wire { Approved("approved"), Changes("changes"), Comment("comment") }

/** What somebody said about a pull request. */
public data class Review(
    val author: String,
    /** What they are in the repository, as GitHub writes it. */
    val role: String,
    val verdict: Opinion?,
    /** The file and the line. */
    val place: String?,
    /** The code was changed since. */
    val isOutdated: Boolean,
    val text: String,
    val isCut: Boolean,
    /** Goes to the agent with the others that do. */
    val asks: Boolean,
)

public data class PullDetail(
    val mark: String,
    val pull: PullRequest,
    /** What needs attention comes first. */
    val checks: List<Check>,
    val reviews: List<Review>,
    val moreChecks: Long,
    val moreReviews: Long,
    /** Milliseconds until it is worth asking again. Null when nothing will change any more. */
    val again: Long?,
)

/** The message that would go to the agent, word for word. */
public data class HandOver(val hand: String, val text: String)

public enum class HandOverKind(override val wire: String) : Wire { Checks("checks"), Reviews("opinions") }

/** What would be lost with a worktree. */
public data class TreeCheck(
    val mark: String,
    val branch: String?,
    val changed: Long,
    val untracked: Long,
    /** Commits that no branch leads to. */
    val unreachable: Long,
    val isMerged: Boolean,
    val hasBackground: Boolean,
    /** That leave the list with it. */
    val sessions: Long,
    val canDeleteBranch: Boolean,
    /** Why the branch stays, in the computer's words. */
    val kept: String?,
    /** The commits of the branch are nowhere else. */
    val losesBranch: Boolean,
    /** False when it is deleted for good. */
    val goesToTrash: Boolean,
    val ignored: Long = 0,
    val hidden: Long = 0,
    val localOnly: Long = 0,
)

/** Null when it was done. */
public fun decodeStop(data: JsonElement?): Stop? {
    val stop = data.fields()["stop"].fieldsOrNull() ?: return null
    val code = stop["why"].text()
    return Stop(
        why = StopReason.entries.find { it.wire == code && code.isNotEmpty() } ?: StopReason.Other,
        code = code,
        name = stop["name"].textOrNull(),
        count = stop["count"].numberOrNull(),
        pull = stop["pull"]?.let(::decodePull),
        detail = stop["detail"].textOrNull(),
    )
}

/** The answer to `pull.ready`, unless there is a [decodeStop]. */
public fun decodePullReady(data: JsonElement?): PullReady {
    val ready = data.fields()
    return PullReady(
        mark = ready["mark"].text(),
        repo = ready["repo"].text(),
        remote = ready["remote"].text(),
        branch = ready["branch"].text(),
        base = ready["base"].text(),
        commits = ready["commits"].list().map { it.text() },
        total = ready["total"].numberOrNull(),
        dirty = ready["dirty"].count(),
        title = ready["title"].text(),
        body = ready["body"].text(),
    )
}

/** The answer to `pull.write`. */
public fun decodePullWords(data: JsonElement?): PullWords = PullWords(data.fields()["title"].text(), data.fields()["body"].text())

/** The answer to `pull.create`. */
public fun decodeCreated(data: JsonElement?): PullRequest = decodePull(data.fields()["pull"])

/** The answer to `pull.checks`. */
public fun decodePullDetail(data: JsonElement?): PullDetail {
    val detail = data.fields()
    return PullDetail(
        mark = detail["mark"].text(),
        pull = decodePull(detail["pull"]),
        checks = detail["checks"].list().map { value ->
            val check = value.fields()
            Check(check["name"].text(), CheckState.entries.find { it.wire == check["state"].textOrNull() } ?: CheckState.Running, check["url"].textOrNull())
        },
        reviews = detail["opinions"].list().map(::decodeReview),
        moreChecks = detail["more_checks"].count(),
        moreReviews = detail["more"].count(),
        again = detail["again"].numberOrNull(),
    )
}

private fun decodeReview(value: JsonElement): Review {
    val review = value.fields()
    return Review(
        author = review["author"].text(),
        role = review["role"].text(),
        verdict = Opinion.entries.find { it.wire == review["verdict"].textOrNull() },
        place = review["place"].textOrNull(),
        isOutdated = review["outdated"].flag(),
        text = review["text"].text(),
        isCut = review["cut"].flag(),
        asks = review["asks"].flag(),
    )
}

/** The answer to `pull.hand`. */
public fun decodeHandOver(data: JsonElement?): HandOver = HandOver(data.fields()["hand"].text(), data.fields()["text"].text())

/** The answer to `session.revert`: the question that was taken back. */
public fun decodeReverted(data: JsonElement?): String = data.fields()["question"].text()

/** The answer to `tree.check`. */
public fun decodeTreeCheck(data: JsonElement?): TreeCheck {
    val check = data.fields()
    return TreeCheck(
        mark = check["mark"].text(),
        branch = check["branch"].textOrNull(),
        changed = check["changed"].count(),
        untracked = check["untracked"].count(),
        unreachable = check["unreachable"].count(),
        isMerged = check["merged"].flag(),
        hasBackground = check["background"].flag(),
        sessions = check["sessions"].count(),
        canDeleteBranch = check["delete"].flag(),
        kept = check["kept"].textOrNull(),
        losesBranch = check["unmerged_delete"].flag(),
        goesToTrash = check["trash"].flag(),
        ignored = check["ignored"].count(),
        hidden = check["hidden"].count(),
        localOnly = check["local_only"].count(),
    )
}
