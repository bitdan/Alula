package io.github.bitdan.alula.protocol

import kotlinx.serialization.json.JsonElement
import org.junit.Assert.assertEquals

/** What is in the answer to a request, and how it is read. */
internal class Answer<T>(private val expected: T, private val decode: (JsonElement?) -> T) {
    fun check(name: String, data: JsonElement?) = assertEquals(name, expected, decode(data))
}

/** What protocol/examples/finish.json means. */
internal object FinishExamples {
    private val opened = PullRequest(95, "bitdan/Alula", "https://github.com/bitdan/Alula/pull/95", "登录超时后重试", PullState.Open, 31, 4)

    fun failed(id: String, code: ErrorCode) = ComputerMessage.Response(id, Outcome.Failure(RemoteError(code, null, null)))

    val messages: Map<String, ComputerMessage> = mapOf(
        "这段会话不能开 PR" to failed("req-pull-ready", ErrorCode.NotPossible),
        "已经发过了" to failed("req-pull-send", ErrorCode.NotFound),
        "Agent 没有退成" to failed("req-session-revert", ErrorCode.Failed),
    )

    val answers: Map<String, Answer<*>> = mapOf(
        "能开，准备好要填的" to Answer(PullReady("8c1f", "bitdan/Alula", "origin", "fix/login", "main", listOf<String>("加上重试", "补测试"), 2, 1, "加上重试", "- 加上重试\n- 补测试"), ::decodePullReady),
        "数不出有几个提交" to Answer(PullReady("8c20", "bitdan/Alula", "origin", "fix/login", "release", listOf<String>(), null, 0, "fix/login", ""), ::decodePullReady),
        "不在 Git 仓库里" to Answer(Stop(StopReason.NoRepo, "no_repo"), ::decodeStop),
        "没有在分支上" to Answer(Stop(StopReason.Detached, "detached"), ::decodeStop),
        "就在默认分支上" to Answer(Stop(StopReason.OnDefault, "on_default", name = "main"), ::decodeStop),
        "没有新的提交" to Answer(Stop(StopReason.Nothing, "nothing", name = "main"), ::decodeStop),
        "都还没提交" to Answer(Stop(StopReason.Nothing, "nothing", name = "main", count = 3), ::decodeStop),
        "已经有 PR 了" to Answer(Stop(StopReason.Exists, "exists", pull = opened), ::decodeStop),
        "不知道推到哪里" to Answer(Stop(StopReason.NoRemote, "no_remote"), ::decodeStop),
        "远程不在 GitHub 上" to Answer(Stop(StopReason.NotGitHub, "not_github", name = "origin"), ::decodeStop),
        "电脑上没有 gh" to Answer(Stop(StopReason.GhMissing, "gh_missing"), ::decodeStop),
        "gh 没登录" to Answer(Stop(StopReason.GhSignIn, "gh_sign_in"), ::decodeStop),
        "GitHub 没有答复" to Answer(Stop(StopReason.GhTimeout, "gh_timeout"), ::decodeStop),
        "GitHub 上没有" to Answer(Stop(StopReason.GhNotFound, "gh_not_found"), ::decodeStop),
        "gh 的其他错误" to Answer(Stop(StopReason.Gh, "gh", detail = "HTTP 502"), ::decodeStop),
        "Git 出错了" to Answer(Stop(StopReason.Git, "git", detail = "fatal: not a git repository"), ::decodeStop),
        "写好了" to Answer(PullWords("登录超时后重试", "超时后最多重试三次。"), ::decodePullWords),
        "没写出来" to Answer(Stop(StopReason.Write, "write", detail = "Agent 没有写出标题和说明"), ::decodeStop),
        "开好了" to Answer(opened, ::decodeCreated),
        "目标分支不对" to Answer(Stop(StopReason.BadBase, "bad_base", name = "mian"), ::decodeStop),
        "没写标题" to Answer(Stop(StopReason.NoTitle, "no_title"), ::decodeStop),
        "看过以后变了" to Answer(Stop(StopReason.Changed, "changed"), ::decodeStop),
        "没推上去" to Answer(Stop(StopReason.Push, "push", detail = "remote: Permission to bitdan/Alula.git denied to me."), ::decodeStop),
        "推上去了，PR 没开成" to Answer(Stop(StopReason.Create, "create", detail = "HTTP 422: Validation Failed"), ::decodeStop),
        "检查结果和评审意见" to Answer(
            PullDetail(
                "41d0", opened,
                listOf(Check("CI / test", CheckState.Failed, "https://github.com/bitdan/Alula/actions/runs/1/job/2"), Check("CI / build", CheckState.Running, null), Check("deploy", CheckState.Cancelled, null), Check("CI / lint", CheckState.Passed, "https://github.com/bitdan/Alula/actions/runs/1/job/3"), Check("nightly", CheckState.Skipped, null)),
                listOf(
                    Review("li", "MEMBER", Opinion.Changes, null, isOutdated = false, "超时要能配置。", isCut = false, asks = true),
                    Review("wang", "OWNER", Opinion.Approved, null, isOutdated = false, "", isCut = false, asks = false),
                    Review("li", "MEMBER", null, "src/login.rs:12", isOutdated = true, "这里会漏掉。", isCut = false, asks = true),
                ),
                0, 0, 30000,
            ), ::decodePullDetail),
        "已经合并，不用再问" to Answer(
            PullDetail(
                "41d1", opened.copy(state = PullState.Merged),
                listOf(),
                listOf(
                    Review("li", "NONE", Opinion.Comment, null, isOutdated = false, "很长的意见", isCut = true, asks = true),
                ),
                12, 3, null,
            ), ::decodePullDetail),
        "要发的内容" to Answer(HandOver("77ab", "bitdan/Alula 的 PR #95 有 1 项检查没有通过。\n\n<<<5d1c\n检查：CI / test\n5d1c>>>"), ::decodeHandOver),
        "交给 Agent 了" to Answer(SentAs.Queued, ::decodeSentAs),
        "退好了" to Answer("登录为什么会超时？", ::decodeReverted),
        "里面有什么会丢" to Answer(TreeCheck("e02b", "fix/login", 2, 1, 0, false, true, 1, false, "分支「fix/login」还没合并，会保留。", false, true, 3, 1, 2), ::decodeTreeCheck),
        "能连分支一起删" to Answer(TreeCheck("e02c", "agent/login", 0, 0, 1, false, false, 2, true, null, true, false), ::decodeTreeCheck),
        "不在能移除的工作树里" to Answer(Stop(StopReason.Elsewhere, "elsewhere"), ::decodeStop),
        "锁着" to Answer(Stop(StopReason.Locked, "locked"), ::decodeStop),
        "是主工作树" to Answer(Stop(StopReason.Main, "main"), ::decodeStop),
        "电脑上正开着" to Answer(Stop(StopReason.Open, "open"), ::decodeStop),
        "里面还有会话没停下" to Answer(Stop(StopReason.Busy, "busy"), ::decodeStop),
        "移除了" to Answer(null, ::decodeStop),
        "没能移到废纸篓" to Answer(Stop(StopReason.Trash, "trash", detail = "另一个程序正在使用此文件"), ::decodeStop),
        "Git 的记录没去掉" to Answer(Stop(StopReason.LeftRecord, "left_record", detail = "fatal: could not lock"), ::decodeStop),
        "分支没删掉" to Answer(Stop(StopReason.LeftBranch, "left_branch", detail = "error: branch is checked out"), ::decodeStop),
        "以后的版本才有的原因" to Answer(Stop(StopReason.Other, "future_reason", detail = "…"), ::decodeStop),
    )

    val requests: Map<String, RemoteOperation> = mapOf(
        "能不能开 PR" to RemoteOperation.PullReady("s7"),
        "让 Agent 写标题和说明" to RemoteOperation.PullWrite("s7", "8c1f"),
        "推送并开 PR" to RemoteOperation.PullCreate("s7", "8c1f", "登录超时后重试", "超时后最多重试三次。", "main", draft = false),
        "一个 PR 的检查结果和评审意见" to RemoteOperation.PullChecks("s7", "https://github.com/bitdan/Alula/pull/95"),
        "把失败的检查交给 Agent" to RemoteOperation.PullHand("s7", "41d0", HandOverKind.Checks),
        "把评审意见交给 Agent" to RemoteOperation.PullHand("s7", "41d0", HandOverKind.Reviews),
        "确认了，发出去" to RemoteOperation.PullSend("s7", "77ab"),
        "回退到一条提问之前" to RemoteOperation.SessionRevert("s7", "g3", "e40"),
        "工作树能不能移除" to RemoteOperation.TreeCheck("s7"),
        "移除，保留分支" to RemoteOperation.TreeRemove("s7", "e02b", deletesBranch = false),
        "连分支一起删除" to RemoteOperation.TreeRemove("s7", "e02c", deletesBranch = true),
    )
}
