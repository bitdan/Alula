// Starting from an issue on GitHub. What it says was written by other people, and is only ever text.

public struct IssueRow: Equatable, Sendable {
    public var number: Int64
    public var title: String
    public var labels: [String]
    /// Unix milliseconds of the last change. Nil when the computer does not know.
    public var at: Int64?
}

/// The open issues of `repo`, one of the `repos` of a project.
public struct IssueList: Equatable, Sendable {
    public var repos: [String]
    public var repo: String
    public var issues: [IssueRow]
    public var more: Bool
    /// Why there are none. Another repository may still have some.
    public var stop: Stop?
}

/// One issue as it goes to the agent. `mark` names what was seen, so that nothing else is sent.
public struct IssueView: Equatable, Sendable {
    public var mark: String
    public var repo: String
    public var number: Int64
    public var url: String
    public var title: String
    public var author: String
    public var isOpen: Bool
    public var text: String
    /// How many comments are left out.
    public var comments: Int64
    /// What the user might ask for.
    public var ask: String
    /// A name for the new branch.
    public var branch: String

    public var name: String { "\(repo)#\(number)" }
}

/// The issue of a new session: what was seen, and the branch to work on.
public struct StartIssue: Equatable, Sendable {
    public var mark: String
    public var branch: String

    public init(mark: String, branch: String) {
        self.mark = mark
        self.branch = branch
    }
}

/// The answer to `issue.list`, unless there is a `decodeIssuesStop`.
public func decodeIssues(_ data: JSONValue?) -> IssueList {
    let list = data.fields
    return IssueList(
        repos: list["repos"].list.map { JSONValue?($0).text },
        repo: list["repo"].text,
        issues: list["issues"].list.map { value in
            let issue = JSONValue?(value).fields
            return IssueRow(
                number: issue["number"].count,
                title: issue["title"].text,
                labels: issue["labels"].list.map { JSONValue?($0).text },
                at: issue["at"].numberOrNil
            )
        },
        more: list["more"].flag,
        stop: decodeStop(data)
    )
}

/// Nil when it is known which repositories there are.
public func decodeIssuesStop(_ data: JSONValue?) -> Stop? {
    data.fields["repos"].list.isEmpty ? decodeStop(data) : nil
}

/// The answer to `issue.get`, unless there is a `decodeStop`.
public func decodeIssue(_ data: JSONValue?) -> IssueView {
    let issue = data.fields
    return IssueView(
        mark: issue["mark"].text,
        repo: issue["repo"].text,
        number: issue["number"].count,
        url: issue["url"].text,
        title: issue["title"].text,
        author: issue["author"].text,
        isOpen: issue["state"].text != "closed",
        text: issue["text"].text,
        comments: issue["comments"].count,
        ask: issue["ask"].text,
        branch: issue["branch"].text
    )
}
