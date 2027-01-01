// Finishing a session: opening a pull request, handing its checks to the agent, removing its worktree.
// What comes from GitHub, from Git and from other people is only ever text.

/// Why something was not done, mostly for the user to sort out.
public enum StopReason: String, Sendable, CaseIterable {
    case noRepo = "no_repo"
    case detached
    case onDefault = "on_default"
    case nothing
    case exists
    case noRemote = "no_remote"
    case notGitHub = "not_github"
    case badBase = "bad_base"
    case noTitle = "no_title"
    case changed
    case push
    case create
    case write
    case git
    case ghMissing = "gh_missing"
    case ghSignIn = "gh_sign_in"
    case ghTimeout = "gh_timeout"
    case ghNotFound = "gh_not_found"
    case gh
    case elsewhere
    case locked
    case main
    case open
    case busy
    case trash
    case leftRecord = "left_record"
    case leftBranch = "left_branch"
    case noGitHub = "no_github"
    case issuesOff = "issues_off"
    case badIssue = "bad_issue"
    case otherRepo = "other_repo"
    case isPull = "is_pull"
    case badBranch = "bad_branch"
    case offline
    /// For what this version does not know.
    case other

    /// The worktree is gone all the same.
    public var isRemoved: Bool { self == .leftRecord || self == .leftBranch }
}

public struct Stop: Equatable, Sendable {
    public var why: StopReason
    /// The reason as the computer names it.
    public var code: String
    public var name: String?
    public var count: Int64?
    /// Already open for this branch.
    public var pull: PullRequest?
    /// What Git, `gh` or the system said.
    public var detail: String?
}

/// What a new pull request would be. `mark` names what was seen, so that nothing else is pushed.
public struct PullReady: Equatable, Sendable {
    public var mark: String
    public var repo: String
    public var remote: String
    public var branch: String
    public var base: String
    /// The first lines, the oldest first.
    public var commits: [String]
    /// Nil when the computer cannot count them.
    public var total: Int64?
    /// Files that are not committed, and so stay behind.
    public var dirty: Int64
    public var title: String
    public var body: String
}

public struct PullWords: Equatable, Sendable {
    public var title: String
    public var body: String
}

public enum CheckState: String, Sendable {
    case failed
    case running
    case cancelled
    case passed
    case skipped
}

public struct Check: Equatable, Sendable {
    public var name: String
    public var state: CheckState
    public var url: String?
}

public enum Opinion: String, Sendable {
    case approved
    case changes
    case comment
}

/// What somebody said about a pull request.
public struct Review: Equatable, Sendable {
    public var author: String
    /// What they are in the repository, as GitHub writes it.
    public var role: String
    public var verdict: Opinion?
    /// The file and the line.
    public var place: String?
    /// The code was changed since.
    public var isOutdated = false
    public var text: String
    public var isCut = false
    /// Goes to the agent with the others that do.
    public var asks: Bool
}

public struct PullDetail: Equatable, Sendable {
    public var mark: String
    public var pull: PullRequest
    /// What needs attention comes first.
    public var checks: [Check]
    public var reviews: [Review]
    public var moreChecks: Int64 = 0
    public var moreReviews: Int64 = 0
    /// Milliseconds until it is worth asking again. Nil when nothing will change any more.
    public var again: Int64?
}

/// The message that would go to the agent, word for word.
public struct HandOver: Equatable, Sendable {
    public var hand: String
    public var text: String
}

public enum HandOverKind: String, Sendable {
    case checks
    case reviews = "opinions"
}

/// What would be lost with a worktree.
public struct TreeCheck: Equatable, Sendable {
    public var mark: String
    public var branch: String?
    public var changed: Int64
    public var untracked: Int64
    /// Commits that no branch leads to.
    public var unreachable: Int64
    public var isMerged: Bool
    public var hasBackground: Bool
    /// That leave the list with it.
    public var sessions: Int64
    public var canDeleteBranch: Bool
    /// Why the branch stays, in the computer's words.
    public var kept: String?
    /// The commits of the branch are nowhere else.
    public var losesBranch = false
    /// False when it is deleted for good.
    public var goesToTrash: Bool
    public var ignored: Int64 = 0
    public var hidden: Int64 = 0
    public var localOnly: Int64 = 0
}

/// Nil when it was done.
public func decodeStop(_ data: JSONValue?) -> Stop? {
    guard let stop = data.fields["stop"].fieldsOrNil else { return nil }
    let code = stop["why"].text
    return Stop(
        why: StopReason(rawValue: code) ?? .other,
        code: code,
        name: stop["name"].textOrNil,
        count: stop["count"].numberOrNil,
        pull: stop["pull"] == nil ? nil : decodePull(stop["pull"]),
        detail: stop["detail"].textOrNil
    )
}

/// The answer to `pull.ready`, unless there is a `decodeStop`.
public func decodePullReady(_ data: JSONValue?) -> PullReady {
    let ready = data.fields
    return PullReady(
        mark: ready["mark"].text,
        repo: ready["repo"].text,
        remote: ready["remote"].text,
        branch: ready["branch"].text,
        base: ready["base"].text,
        commits: ready["commits"].list.map { JSONValue?($0).text },
        total: ready["total"].numberOrNil,
        dirty: ready["dirty"].count,
        title: ready["title"].text,
        body: ready["body"].text
    )
}

/// The answer to `pull.write`.
public func decodePullWords(_ data: JSONValue?) -> PullWords {
    PullWords(title: data.fields["title"].text, body: data.fields["body"].text)
}

/// The answer to `pull.create`.
public func decodeCreated(_ data: JSONValue?) -> PullRequest {
    decodePull(data.fields["pull"])
}

/// The answer to `pull.checks`.
public func decodePullDetail(_ data: JSONValue?) -> PullDetail {
    let detail = data.fields
    return PullDetail(
        mark: detail["mark"].text,
        pull: decodePull(detail["pull"]),
        checks: detail["checks"].list.map { value in
            let check = JSONValue?(value).fields
            return Check(name: check["name"].text, state: CheckState(rawValue: check["state"].text) ?? .running, url: check["url"].textOrNil)
        },
        reviews: detail["opinions"].list.map { decodeReview($0) },
        moreChecks: detail["more_checks"].count,
        moreReviews: detail["more"].count,
        again: detail["again"].numberOrNil
    )
}

private func decodeReview(_ value: JSONValue?) -> Review {
    let review = value.fields
    return Review(
        author: review["author"].text,
        role: review["role"].text,
        verdict: Opinion(rawValue: review["verdict"].text),
        place: review["place"].textOrNil,
        isOutdated: review["outdated"].flag,
        text: review["text"].text,
        isCut: review["cut"].flag,
        asks: review["asks"].flag
    )
}

/// The answer to `pull.hand`.
public func decodeHandOver(_ data: JSONValue?) -> HandOver {
    HandOver(hand: data.fields["hand"].text, text: data.fields["text"].text)
}

/// The answer to `session.revert`: the question that was taken back.
public func decodeReverted(_ data: JSONValue?) -> String {
    data.fields["question"].text
}

/// The answer to `tree.check`.
public func decodeTreeCheck(_ data: JSONValue?) -> TreeCheck {
    let check = data.fields
    return TreeCheck(
        mark: check["mark"].text,
        branch: check["branch"].textOrNil,
        changed: check["changed"].count,
        untracked: check["untracked"].count,
        unreachable: check["unreachable"].count,
        isMerged: check["merged"].flag,
        hasBackground: check["background"].flag,
        sessions: check["sessions"].count,
        canDeleteBranch: check["delete"].flag,
        kept: check["kept"].textOrNil,
        losesBranch: check["unmerged_delete"].flag,
        goesToTrash: check["trash"].flag,
        ignored: check["ignored"].count,
        hidden: check["hidden"].count,
        localOnly: check["local_only"].count
    )
}
