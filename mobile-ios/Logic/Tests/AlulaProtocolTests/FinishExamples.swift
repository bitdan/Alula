@testable import AlulaProtocol

/// What protocol/examples/finish.json means.
enum FinishExamples {
    private static let opened = PullRequest(
        number: 95, repo: "bitdan/Alula", url: "https://github.com/bitdan/Alula/pull/95", title: "登录超时后重试", state: .open, added: 31, deleted: 4
    )
    private static var merged: PullRequest {
        var pull = opened
        pull.state = .merged
        return pull
    }

    static let messages: [String: ComputerMessage] = [
        "这段会话不能开 PR": .response(id: "req-pull-ready", outcome: .failure(RemoteError(code: .notPossible, min: nil, max: nil))),
        "已经发过了": .response(id: "req-pull-send", outcome: .failure(RemoteError(code: .notFound, min: nil, max: nil))),
        "Agent 没有退成": .response(id: "req-session-revert", outcome: .failure(RemoteError(code: .failed, min: nil, max: nil))),
    ]

    static func answers() -> [String: DecodingTests.Check] {
        var checks: [String: DecodingTests.Check] = [:]
        checks["能开，准备好要填的"] = DecodingTests.answer(PullReady(
            mark: "8c1f", repo: "bitdan/Alula", remote: "origin", branch: "fix/login", base: "main",
            commits: ["加上重试", "补测试"], total: 2, dirty: 1, title: "加上重试", body: "- 加上重试\n- 补测试"
        ), decodePullReady)
        checks["数不出有几个提交"] = DecodingTests.answer(PullReady(
            mark: "8c20", repo: "bitdan/Alula", remote: "origin", branch: "fix/login", base: "release",
            commits: [], dirty: 0, title: "fix/login", body: ""
        ), decodePullReady)
        checks["不在 Git 仓库里"] = DecodingTests.answer(Stop(why: .noRepo, code: "no_repo"), decodeStop)
        checks["没有在分支上"] = DecodingTests.answer(Stop(why: .detached, code: "detached"), decodeStop)
        checks["就在默认分支上"] = DecodingTests.answer(Stop(why: .onDefault, code: "on_default", name: "main"), decodeStop)
        checks["没有新的提交"] = DecodingTests.answer(Stop(why: .nothing, code: "nothing", name: "main"), decodeStop)
        checks["都还没提交"] = DecodingTests.answer(Stop(why: .nothing, code: "nothing", name: "main", count: 3), decodeStop)
        checks["已经有 PR 了"] = DecodingTests.answer(Stop(why: .exists, code: "exists", pull: opened), decodeStop)
        checks["不知道推到哪里"] = DecodingTests.answer(Stop(why: .noRemote, code: "no_remote"), decodeStop)
        checks["远程不在 GitHub 上"] = DecodingTests.answer(Stop(why: .notGitHub, code: "not_github", name: "origin"), decodeStop)
        checks["电脑上没有 gh"] = DecodingTests.answer(Stop(why: .ghMissing, code: "gh_missing"), decodeStop)
        checks["gh 没登录"] = DecodingTests.answer(Stop(why: .ghSignIn, code: "gh_sign_in"), decodeStop)
        checks["GitHub 没有答复"] = DecodingTests.answer(Stop(why: .ghTimeout, code: "gh_timeout"), decodeStop)
        checks["GitHub 上没有"] = DecodingTests.answer(Stop(why: .ghNotFound, code: "gh_not_found"), decodeStop)
        checks["gh 的其他错误"] = DecodingTests.answer(Stop(why: .gh, code: "gh", detail: "HTTP 502"), decodeStop)
        checks["Git 出错了"] = DecodingTests.answer(Stop(why: .git, code: "git", detail: "fatal: not a git repository"), decodeStop)
        checks["写好了"] = DecodingTests.answer(PullWords(title: "登录超时后重试", body: "超时后最多重试三次。"), decodePullWords)
        checks["没写出来"] = DecodingTests.answer(Stop(why: .write, code: "write", detail: "Agent 没有写出标题和说明"), decodeStop)
        checks["开好了"] = DecodingTests.answer(opened, decodeCreated)
        checks["目标分支不对"] = DecodingTests.answer(Stop(why: .badBase, code: "bad_base", name: "mian"), decodeStop)
        checks["没写标题"] = DecodingTests.answer(Stop(why: .noTitle, code: "no_title"), decodeStop)
        checks["看过以后变了"] = DecodingTests.answer(Stop(why: .changed, code: "changed"), decodeStop)
        checks["没推上去"] = DecodingTests.answer(Stop(why: .push, code: "push", detail: "remote: Permission to bitdan/Alula.git denied to me."), decodeStop)
        checks["推上去了，PR 没开成"] = DecodingTests.answer(Stop(why: .create, code: "create", detail: "HTTP 422: Validation Failed"), decodeStop)
        checks["检查结果和评审意见"] = DecodingTests.answer(PullDetail(
            mark: "41d0", pull: opened,
            checks: [
                Check(name: "CI / test", state: .failed, url: "https://github.com/bitdan/Alula/actions/runs/1/job/2"),
                Check(name: "CI / build", state: .running),
                Check(name: "deploy", state: .cancelled),
                Check(name: "CI / lint", state: .passed, url: "https://github.com/bitdan/Alula/actions/runs/1/job/3"),
                Check(name: "nightly", state: .skipped),
            ],
            reviews: [
                Review(author: "li", role: "MEMBER", verdict: .changes, text: "超时要能配置。", asks: true),
                Review(author: "wang", role: "OWNER", verdict: .approved, text: "", asks: false),
                Review(author: "li", role: "MEMBER", place: "src/login.rs:12", isOutdated: true, text: "这里会漏掉。", asks: true),
            ],
            moreReviews: 0, again: 30000
        ), decodePullDetail)
        checks["已经合并，不用再问"] = DecodingTests.answer(PullDetail(
            mark: "41d1", pull: merged,
            checks: [],
            reviews: [
                Review(author: "li", role: "NONE", verdict: .comment, text: "很长的意见", isCut: true, asks: true),
            ],
            moreChecks: 12, moreReviews: 3
        ), decodePullDetail)
        checks["要发的内容"] = DecodingTests.answer(HandOver(hand: "77ab", text: "bitdan/Alula 的 PR #95 有 1 项检查没有通过。\n\n<<<5d1c\n检查：CI / test\n5d1c>>>"), decodeHandOver)
        checks["交给 Agent 了"] = DecodingTests.answer(SentAs.queued, decodeSentAs)
        checks["退好了"] = DecodingTests.answer("登录为什么会超时？", decodeReverted)
        checks["里面有什么会丢"] = DecodingTests.answer(TreeCheck(
            mark: "e02b", branch: "fix/login", changed: 2, untracked: 1, unreachable: 0, isMerged: false,
            hasBackground: true, sessions: 1, canDeleteBranch: false, kept: "分支「fix/login」还没合并，会保留。", goesToTrash: true, ignored: 3, hidden: 1, localOnly: 2
        ), decodeTreeCheck)
        checks["能连分支一起删"] = DecodingTests.answer(TreeCheck(
            mark: "e02c", branch: "agent/login", changed: 0, untracked: 0, unreachable: 1, isMerged: false,
            hasBackground: false, sessions: 2, canDeleteBranch: true, losesBranch: true, goesToTrash: false
        ), decodeTreeCheck)
        checks["不在能移除的工作树里"] = DecodingTests.answer(Stop(why: .elsewhere, code: "elsewhere"), decodeStop)
        checks["锁着"] = DecodingTests.answer(Stop(why: .locked, code: "locked"), decodeStop)
        checks["是主工作树"] = DecodingTests.answer(Stop(why: .main, code: "main"), decodeStop)
        checks["电脑上正开着"] = DecodingTests.answer(Stop(why: .open, code: "open"), decodeStop)
        checks["里面还有会话没停下"] = DecodingTests.answer(Stop(why: .busy, code: "busy"), decodeStop)
        checks["移除了"] = DecodingTests.answer(nil, decodeStop)
        checks["没能移到废纸篓"] = DecodingTests.answer(Stop(why: .trash, code: "trash", detail: "另一个程序正在使用此文件"), decodeStop)
        checks["Git 的记录没去掉"] = DecodingTests.answer(Stop(why: .leftRecord, code: "left_record", detail: "fatal: could not lock"), decodeStop)
        checks["分支没删掉"] = DecodingTests.answer(Stop(why: .leftBranch, code: "left_branch", detail: "error: branch is checked out"), decodeStop)
        checks["以后的版本才有的原因"] = DecodingTests.answer(Stop(why: .other, code: "future_reason", detail: "…"), decodeStop)
        return checks
    }

    static let requests: [String: RemoteOperation] = [
        "能不能开 PR": .pullReady(session: "s7"),
        "让 Agent 写标题和说明": .pullWrite(session: "s7", mark: "8c1f"),
        "推送并开 PR": .pullCreate(
            session: "s7", mark: "8c1f", title: "登录超时后重试", body: "超时后最多重试三次。", base: "main", draft: false
        ),
        "一个 PR 的检查结果和评审意见": .pullChecks(session: "s7", url: "https://github.com/bitdan/Alula/pull/95"),
        "把失败的检查交给 Agent": .pullHand(session: "s7", mark: "41d0", what: .checks),
        "把评审意见交给 Agent": .pullHand(session: "s7", mark: "41d0", what: .reviews),
        "确认了，发出去": .pullSend(session: "s7", hand: "77ab"),
        "回退到一条提问之前": .sessionRevert(session: "s7", gen: "g3", entry: "e40"),
        "工作树能不能移除": .treeCheck(session: "s7"),
        "移除，保留分支": .treeRemove(session: "s7", mark: "e02b", deletesBranch: false),
        "连分支一起删除": .treeRemove(session: "s7", mark: "e02c", deletesBranch: true),
    ]
}
