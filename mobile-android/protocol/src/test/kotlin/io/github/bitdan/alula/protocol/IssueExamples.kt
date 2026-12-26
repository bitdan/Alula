package io.github.bitdan.alula.protocol

/** What protocol/examples/issues.json means. */
internal object IssueExamples {
    private const val PROJECT = "F:\\project\\Winc"
    private const val REPO = "DEEIX-AI/Winc"
    private val repos = listOf("bitdan/Alula", REPO)

    val answers: Map<String, Answer<*>> = mapOf(
        "开着的 Issue" to Answer(
            IssueList(
                repos, REPO, more = false,
                issues = listOf(
                    IssueRow(2933, "支持指定 UI 的行高", listOf("area: settings"), 1_798_278_933_000),
                    IssueRow(2931, "总是新建独立窗口", emptyList(), null),
                ),
            ),
            ::decodeIssues,
        ),
        "这个仓库没有开启 Issue" to Answer(IssueList(repos, "bitdan/Alula", emptyList(), false, Stop(StopReason.IssuesOff, "issues_off")), ::decodeIssues),
        "项目不在 GitHub 上" to Answer(Stop(StopReason.NoGitHub, "no_github"), ::decodeIssuesStop),
        "连不上 GitHub" to Answer(Stop(StopReason.Offline, "offline"), ::decodeIssuesStop),
        "Issue 的内容" to Answer(
            IssueView(
                "9a0c", REPO, 2933, "https://github.com/DEEIX-AI/Winc/issues/2933", "支持指定 UI 的行高", "li", true,
                "现在的行高太小。\n\n- 设置里加一项", 2, "处理这个 Issue。", "agent/issue-2933-ui",
            ),
            ::decodeIssue,
        ),
        "已经关闭的 Issue" to Answer(
            IssueView("9a0d", REPO, 12, "https://github.com/DEEIX-AI/Winc/issues/12", "闪退", "wang", false, "", 0, "处理这个 Issue。", "agent/issue-12"),
            ::decodeIssue,
        ),
        "看不懂是哪个 Issue" to Answer(Stop(StopReason.BadIssue, "bad_issue"), ::decodeStop),
        "不是这个项目的仓库" to Answer(Stop(StopReason.OtherRepo, "other_repo", name = "li/app"), ::decodeStop),
        "是 PR，不是 Issue" to Answer(Stop(StopReason.IsPull, "is_pull", name = "98"), ::decodeStop),
        "分支名不能用" to Answer(Stop(StopReason.BadBranch, "bad_branch", name = "a..b"), ::decodeStop),
    )

    val requests: Map<String, RemoteOperation> = mapOf(
        "有哪些 Issue" to RemoteOperation.IssueList(PROJECT),
        "在另一个仓库里搜" to RemoteOperation.IssueList(PROJECT, REPO, "行高"),
        "看一个 Issue" to RemoteOperation.IssueGet(PROJECT, REPO, "2933"),
        "从 Issue 新建" to RemoteOperation.SessionStart(
            PROJECT, "claude", "处理这个 Issue。", worktree = true, issue = StartIssue("9a0c", "agent/issue-2933-ui"),
        ),
    )
}
