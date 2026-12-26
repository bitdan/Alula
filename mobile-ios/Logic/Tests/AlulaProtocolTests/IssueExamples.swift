@testable import AlulaProtocol

/// What protocol/examples/issues.json means.
enum IssueExamples {
    private static let project = #"F:\project\Winc"#
    private static let repo = "DEEIX-AI/Winc"
    private static let repos = ["bitdan/Alula", repo]

    static func answers() -> [String: DecodingTests.Check] {
        var checks: [String: DecodingTests.Check] = [:]
        checks["开着的 Issue"] = DecodingTests.answer(IssueList(repos: repos, repo: repo, issues: [
            IssueRow(number: 2933, title: "支持指定 UI 的行高", labels: ["area: settings"], at: 1_798_278_933_000),
            IssueRow(number: 2931, title: "总是新建独立窗口", labels: []),
        ], more: false), decodeIssues)
        checks["这个仓库没有开启 Issue"] = DecodingTests.answer(
            IssueList(repos: repos, repo: "bitdan/Alula", issues: [], more: false, stop: Stop(why: .issuesOff, code: "issues_off")), decodeIssues
        )
        checks["项目不在 GitHub 上"] = DecodingTests.answer(Stop(why: .noGitHub, code: "no_github"), decodeIssuesStop)
        checks["连不上 GitHub"] = DecodingTests.answer(Stop(why: .offline, code: "offline"), decodeIssuesStop)
        checks["Issue 的内容"] = DecodingTests.answer(IssueView(
            mark: "9a0c", repo: repo, number: 2933, url: "https://github.com/DEEIX-AI/Winc/issues/2933", title: "支持指定 UI 的行高", author: "li",
            isOpen: true, text: "现在的行高太小。\n\n- 设置里加一项", comments: 2, ask: "处理这个 Issue。", branch: "agent/issue-2933-ui"
        ), decodeIssue)
        checks["已经关闭的 Issue"] = DecodingTests.answer(IssueView(
            mark: "9a0d", repo: repo, number: 12, url: "https://github.com/DEEIX-AI/Winc/issues/12", title: "闪退", author: "wang",
            isOpen: false, text: "", comments: 0, ask: "处理这个 Issue。", branch: "agent/issue-12"
        ), decodeIssue)
        checks["看不懂是哪个 Issue"] = DecodingTests.answer(Stop(why: .badIssue, code: "bad_issue"), decodeStop)
        checks["不是这个项目的仓库"] = DecodingTests.answer(Stop(why: .otherRepo, code: "other_repo", name: "li/app"), decodeStop)
        checks["是 PR，不是 Issue"] = DecodingTests.answer(Stop(why: .isPull, code: "is_pull", name: "98"), decodeStop)
        checks["分支名不能用"] = DecodingTests.answer(Stop(why: .badBranch, code: "bad_branch", name: "a..b"), decodeStop)
        return checks
    }

    static let requests: [String: RemoteOperation] = [
        "有哪些 Issue": .issueList(project: project),
        "在另一个仓库里搜": .issueList(project: project, repo: repo, search: "行高"),
        "看一个 Issue": .issueGet(project: project, repo: repo, issue: "2933"),
        "从 Issue 新建": .sessionStart(
            project: project, agent: "claude", text: "处理这个 Issue。", worktree: true, issue: StartIssue(mark: "9a0c", branch: "agent/issue-2933-ui")
        ),
    ]
}
