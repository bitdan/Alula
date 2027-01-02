import Testing

@testable import AlulaProtocol

/// Every example from the computer, and what it has to become in both apps.
struct DecodingTests {
    @Test func validatesTheWholeBatchBeforeDelivery() {
        let event = JSONValue.object(["t": .string("event"), "event": .string("future")])
        func batch(_ items: [JSONValue]) -> JSONValue {
            .object(["t": .string("batch"), "messages": .array(items)])
        }
        func limit(_ value: JSONValue) -> Int {
            decodeHello(.object(["capabilities": .object(["eventBatch": value])])).batchLimit
        }
        #expect(decodeHello(nil).batchLimit == 1)
        for invalid in [JSONValue.number(0), .number(-1), .number(2.5), .number(33), .bool(true), .string("2")] {
            #expect(limit(invalid) == 1)
        }
        #expect(decodeMessages(batch([event, event]), allowBatch: true, batchLimit: limit(.number(2)))?.count == 2)
        #expect(decodeMessages(batch([event, event]), allowBatch: true, batchLimit: 1) == nil)
        #expect(decodeMessages(batch([event, event, event]), allowBatch: true, batchLimit: 2) == nil)
        #expect(decodeMessages(batch(Array(repeating: event, count: 32)), allowBatch: true)?.count == 32)
        #expect(decodeMessages(batch(Array(repeating: event, count: 33)), allowBatch: true) == nil)
        #expect(decodeMessages(batch([event, event]), allowBatch: false) == nil)
        for kind in ["res", "batch", "req"] {
            #expect(decodeMessages(batch([event, .object(["t": .string(kind)])]), allowBatch: true) == nil)
        }
    }

    @Test func acceptsOnlySafePositiveTransferSequences() throws {
        for invalid in ["0", "-1", "1.5", "\"1\"", "9007199254740992"] {
            #expect(decodeTransferItem(try json(#"{"seq":\#(invalid)}"#)).seq == nil)
        }
        #expect(decodeTransferItem(try json(#"{"seq":9007199254740991}"#)).seq == 9_007_199_254_740_991)
    }

    private static let usual = PermissionMode(id: "default", name: "默认", fullAuto: false)
    private static let fullAuto = PermissionMode(id: "bypassPermissions", name: "全自动", fullAuto: true)
    private static let session = Session(
        id: "s7",
        record: "claude:3f0c2a9e-0000-4000-8000-000000000001",
        title: "修登录超时",
        agent: "claude",
        folder: "Winc",
        project: nil,
        branch: "fix/login",
        state: .asking,
        since: 1_798_012_800_000,
        touched: 1_798_012_860_000,
        mode: "default",
        fullAuto: false,
        modes: [PermissionMode(id: "plan", name: "规划", fullAuto: false), usual, fullAuto],
        model: "Opus",
        effort: "高",
        carry: ["codex"],
        canSteer: true,
        fork: .any,
        queue: [QueuedMessage(text: "跑一下测试", sent: "req-queued", cut: nil)],
        held: false,
        cards: [],
        muted: false,
        abilities: [.forkAll, .pin, .rename, .archive, .delete],
        pinned: true
    )

    private static let asked = Entry(id: "e40", at: 40, rev: 107, kind: .user, text: "登录为什么会超时？", sent: "req-message-send", canRevert: true)
    private static let answered = Entry(id: "e41", at: 41, rev: 108, kind: .agent, text: "找到原因了：**重试**没有上限。")
    private static let tested = Entry(
        id: "e42", at: 42, rev: 109, kind: .tool, text: "",
        tool: ToolDetail(
            title: "$ cargo test", result: "退出码 0", state: .ok, detail: "test result: ok. 12 passed", format: .output, cut: nil
        )
    )
    private static let finished = Entry(
        id: "e43", at: 43, rev: 110, kind: .agent, text: "改好了。", took: 42000, tokens: Tokens(input: 18200, output: 640), ended: 1798012860000
    )
    private static let built = buildFailure(detail: "error[E0308]: mismatched types", cut: 734003)
    private static let high = Effort(id: "high", name: "高")
    private static let project = Project(path: #"F:\project\Winc"#, name: "Winc")

    private static func buildFailure(detail: String, cut: Int64?) -> Entry {
        Entry(
            id: "e39", at: 39, rev: 90, kind: .tool, text: "",
            tool: ToolDetail(title: "$ cargo build", result: "退出码 101", state: .failed, detail: detail, format: .output, cut: cut)
        )
    }

    private static func done(_ id: String) -> ComputerMessage {
        .response(id: id, outcome: .success(.object([:])))
    }

    private static func failed(_ id: String, _ code: ErrorCode, min: Int64? = nil, max: Int64? = nil) -> ComputerMessage {
        .response(id: id, outcome: .failure(RemoteError(code: code, min: min, max: max)))
    }

    private static func entries(
        _ rev: Int64, gen: String = "g3", reset: Bool = false, more: Bool = false, entry: Entry? = nil, append: EntryAppend? = nil
    ) -> ComputerMessage {
        let update = EntriesUpdate(
            gen: gen, rev: rev, reset: reset, more: more, entries: entry.map { [$0] } ?? [], append: append.map { [$0] } ?? []
        )
        return .entries(session: "s7", update: update)
    }

    private static func card(
        _ content: CardContent, _ id: String, _ decisions: [Decision] = [], remember: Remember? = nil
    ) -> ComputerMessage {
        var session = Self.session
        session.cards = [Card(id: id, decisions: decisions, remember: remember, content: content)]
        return .sessions(changed: [session], removed: [])
    }

    private static func changed(removed: [String] = [], _ change: (inout Session) -> Void) -> ComputerMessage {
        var session = Self.session
        change(&session)
        return .sessions(changed: [session], removed: removed)
    }

    /// Events, refusals and answers without content. In parts, or the compiler takes too long.
    private static let messages = connection
        .merging(conversation) { first, _ in first }
        .merging(actions) { first, _ in first }
        .merging(cards) { first, _ in first }
        .merging(progress) { first, _ in first }

    private static let server = BackgroundTask(id: "3", title: "npm run dev", state: .running, since: 1_798_012_820_000)

    private static var tasks: [BackgroundTask] {
        var stopping = server
        stopping.isStopping = true
        let watch = BackgroundTask(
            id: "4", title: "cargo watch", state: .running, since: 1_798_012_830_000, stopError: "没能停止：no such task"
        )
        let build = BackgroundTask(id: "2", title: "cargo build", state: .failed, since: 1_798_012_700_000, took: 61000, exit: 101)
        let log = BackgroundTask(
            id: "1", title: "监视日志", state: .interrupted, since: 1_798_012_600_000, took: 5000, error: "connection lost"
        )
        return [stopping, watch, build, log]
    }

    private static var opened: [Session] {
        var first = session
        first.state = .idle
        first.since = nil
        first.queue = []
        var second = first
        first.pulls = PullSummary(count: 2, state: .open)
        second.id = "s8"
        second.record = "codex:77e0"
        second.pulls = PullSummary(count: 1, state: nil)
        return [first, second]
    }

    private static let progress: [String: ComputerMessage] = [
        "进度": .progress(session: "s7", progress: SessionProgress(
            plan: [
                PlanStep(text: "查超时在哪里", state: .done),
                PlanStep(text: "加上重试", state: .active),
                PlanStep(text: "补测试", state: .pending),
            ],
            agents: [
                Subagent(title: "看测试怎么写的", state: .done, since: 1_798_012_800_000, took: 8200),
                Subagent(title: "找出全部调用", state: .running, since: 1_798_012_810_000),
                Subagent(title: "查旧的提交", state: .failed, since: 1_798_012_811_000, took: 500),
            ],
            tasks: tasks,
            more: false
        )),
        "还没有进度": .progress(session: "s7", progress: SessionProgress(plan: [], agents: [], tasks: [], more: false)),
        "开过 PR": .sessions(changed: opened, removed: []),
        "后台任务不在了": failed("req-task-output", .notFound),
        "请 Agent 停止了": done("req-task-stop"),
        "后台任务已经结束": failed("req-task-stop", .alreadyHandled),
    ]

    private static let connection: [String: ComputerMessage] = [
        "配对失败": failed("req-pair", .pairFailed),
        "没有共同的版本": failed("req-hello", .unsupportedVersion, min: 3, max: 3),
        "没配对或已撤销": failed("req-hello", .notPaired),
        "保持连接的答复": done("req-ping"),
        "离开电脑了": .presentChanged(false),
        "地址变了": .addressesChanged(["192.168.1.31:27866", "100.101.2.3:27866"]),
        "权限改了": .accessChanged(.fullAuto),
        "断开：quit": .bye(.quit),
        "断开：disabled": .bye(.disabled),
        "断开：revoked": .bye(.revoked),
        "断开：replaced": .bye(.replaced),
    ]

    private static let conversation: [String: ComputerMessage] = [
        "流式回答：接在后面": entries(111, append: EntryAppend(id: "e43", base: 110, rev: 111, text: "再补一个测试。", detail: "")),
        "新条目": entries(112, entry: Entry(id: "e44", at: 44, rev: 112, kind: .note, text: "已停止")),
        "正在运行的工具": entries(113, entry: Entry(
            id: "e45", at: 45, rev: 113, kind: .tool, text: "",
            tool: ToolDetail(title: "$ cargo test", result: "", state: .running, detail: "Compiling\n", format: .output, cut: nil)
        )),
        "工具的输出也能接着送": entries(114, append: EntryAppend(id: "e45", base: 113, rev: 114, text: "", detail: "running 12 tests\n")),
        "超过上限以后只有大小变": entries(115, append: EntryAppend(id: "e45", base: 114, rev: 115, text: "", detail: "", detailCut: 20480)),
        "回退之后换了一串": entries(116, gen: "g4", reset: true, more: true, entry: Entry(
            id: "e40", at: 40, rev: 116, kind: .user, text: "登录为什么会超时？", sent: "req-message-send"
        )),
        "不认识的条目按说明文字显示":
            entries(117, gen: "g4", entry: Entry(id: "e41", at: 41, rev: 117, kind: .note, text: "新版本才有的内容")),
        "改了文件的工具": entries(114, entry: Entry(
            id: "e46", at: 46, rev: 114, kind: .tool, text: "",
            tool: ToolDetail(
                title: "修改 src/login.rs", result: "+1 −1", state: .ok, detail: "@@ -2 +2 @@\n-    once();\n+    retry();",
                format: .diff, cut: nil, file: "src/login.rs"
            )
        )),
        "关上了": done("req-session-close"),
        "会话不在了": failed("req-session-open", .notFound),
    ]

    private static let actions: [String: ComputerMessage] = [
        "这家 Agent 不能追加": failed("req-message-send", .notPossible),
        "要在电脑上先确认": failed("req-message-send", .needsComputer),
        "Agent 启动不了": failed("req-message-send", .failed),
        "图片没传完或已经丢掉": failed("req-message-image", .imageMissing),
        "停下了": done("req-turn-stop"),
        "放行了": done("req-queue-next"),
        "没有停着的消息": failed("req-queue-next", .notPossible),
        "设备没有全自动的权限": failed("req-mode-set", .forbidden),
        "换好了": done("req-model-set"),
        "记下了": done("req-session-seen"),
        "静音了": done("req-session-mute"),
        "收藏了": done("req-session-pin"),
        "还有后台任务在跑，没有归档": failed("req-session-archive", .backgroundRunning),
        "正在回答，不能归档": failed("req-session-archive", .notPossible),
        "没删成": failed("req-session-delete-2", .failed),
        "文件不在，或者不在会话的目录里": failed("req-file-read", .notFound),
        "没有这个请求": failed("req-future", .unknownOp),
        "参数不对": failed("req-turn-stop", .badRequest),
    ]

    private static let cards: [String: ComputerMessage] = [
        "运行命令": card(
            .command(command: "cargo test --workspace", folder: "F:/project/Winc", reason: ""),
            "c12", [.allow, .allowRemember, .deny], remember: .always
        ),
        "改文件": card(
            .files(reason: "", files: [
                FileChange(path: "src/login.rs", change: .update, diff: "@@ -1 +1 @@\n-retry()\n+retry(3)\n", cut: nil),
                FileChange(path: "src/big.rs", change: .add, diff: "@@ -0,0 +1 @@\n+…\n", cut: 90210),
            ]),
            "c13", [.allow, .allowRemember, .deny], remember: .session
        ),
        "额外权限": card(
            .permissions(reason: "下载依赖", permissions: [
                PermissionRequest(kind: "network", path: nil),
                PermissionRequest(kind: "write", path: "C:/temp"),
            ]),
            "c14", [.allow, .deny, .cancel]
        ),
        "别的工具": card(.tool(name: "WebFetch", detail: "https://example.com"), "c15", [.allow, .deny]),
        "交给 Codex": card(
            .delegation(title: "补测试", text: "给登录重试补单元测试", folder: "F:/project/Winc", worktree: true, mode: "auto"),
            "c16", [.allow, .deny]
        ),
        "运行准备命令": changed { session in
            session.record = nil
            session.branch = nil
            session.since = nil
            session.state = .asking
            session.cards = [Card(
                id: "c21",
                decisions: [.allow, .deny],
                remember: nil,
                content: .setup(command: "npm ci && npm run build", folder: ".", repo: "F:/project/Winc", env: ["CI=1"])
            )]
        },
        "计划": card(.plan(text: "1. 加上限\n2. 补测试"), "c17", [.allow, .deny]),
        "提问": card(
            .questions([
                Question(
                    header: "范围",
                    question: "要改哪些？",
                    options: [
                        QuestionOption(label: "登录", description: "只改登录"),
                        QuestionOption(label: "全部", description: ""),
                    ],
                    multi: true,
                    other: true
                ),
            ]),
            "c18"
        ),
        "放不下，只能在电脑上答": card(.computer(text: "内容太长，请到电脑上处理"), "c19"),
        "不认识的卡片，不给按钮": card(.computer(text: ""), "c20"),
        "答复生效": done("req-card-answer"),
        "已经处理过": failed("req-card-answer", .alreadyHandled),
        "停止以后，排队的消息停着": changed { session in
            session.state = .idle
            session.since = nil
            session.held = true
        },
        "卡片没了，会话移除": changed(removed: ["s3"]) { session in
            session.state = .running
            session.queue = []
        },
        "有后台任务在跑": changed { session in
            session.state = .idle
            session.since = nil
            session.queue = []
            session.background = true
        },
        "列表里的一行：计划做到第几步": changed { session in
            session.state = .running
            session.queue = []
            session.brief = Brief(text: "推送分支", step: 4, steps: 5)
        },
        "列表里的一行：最后一段回答的开头": changed { session in
            session.state = .done
            session.since = nil
            session.queue = []
            session.brief = Brief(text: "四份已改好，还没提交。")
        },
    ]

    /// Checks one answer that only the one who asked can read.
    typealias Check = (JSONValue?) -> Bool

    static func answer<T: Equatable>(_ expected: T, _ decode: @escaping (JSONValue?) -> T) -> Check {
        { data in decode(data) == expected }
    }

    private static func hello() -> Hello {
        var session = Self.session
        session.state = .running
        session.project = project
        session.abilities.formUnion([.openPull, .revert, .removeTree])
        return Hello(
            protocol: 3,
            epoch: "b1f0",
            access: .operate,
            computer: ComputerInfo(name: "WORK-PC", version: "0.3.1030", platform: "windows"),
            addresses: ["192.168.1.20:27866", "[fd00::5]:27866"],
            present: true,
            images: ImageLimits(count: 6, bytes: 2_097_152),
            sessions: [session],
            canSeeArchive: true,
            canSeeFiles: true,
            canSeeProgress: true,
            canFinish: true,
            transfer: TransferLimits(bytes: 2_147_483_648, text: 65_536, window: 8_388_608),
            batchLimit: 32,
            protobufAppend: true,
            zstd: true
        )
    }

    private static func compared() -> Changes {
        let logo = ChangedFile(path: "assets/logo.png", from: nil, change: .add, added: nil, deleted: nil, isGuess: false, isOutside: false)
        let login = ChangedFile(path: "src/login.rs", from: nil, change: .update, added: 12, deleted: 3, isGuess: false, isOutside: false)
        let retry = ChangedFile(path: "src/retry.rs", from: "src/again.rs", change: .update, added: 1, deleted: 1, isGuess: false, isOutside: false)
        return Changes(base: "main", files: [logo, login, retry], more: false)
    }

    private static func noted() -> Changes {
        let old = ChangedFile(path: "src/old.rs", from: nil, change: .delete, added: 0, deleted: 40, isGuess: true, isOutside: false)
        let notes = ChangedFile(path: #"C:\Users\me\notes.md"#, from: nil, change: .update, added: 1, deleted: 0, isGuess: false, isOutside: true)
        return Changes(base: nil, files: [old, notes], more: false)
    }

    private static func archive() -> Archive {
        let dependencies = ArchivedSession(
            record: "claude:9a1b2c3d-0000-4000-8000-000000000002", title: "升级依赖", agent: "claude", folder: "Winc",
            project: project, branch: "chore/deps", touched: 1_797_012_860_000, abilities: [.delete]
        )
        let manual = ArchivedSession(
            record: "codex:77e0", title: "写说明", agent: "codex", folder: "site",
            project: Project(path: #"F:\project\site"#, name: "site"), branch: nil, touched: 0, abilities: [.delete, .deleteForever]
        )
        return Archive(sessions: [dependencies, manual], more: false)
    }

    private static func pulls() -> PullRequests {
        let latest = PullRequest(number: 95, repo: "bitdan/Alula", url: "https://github.com/bitdan/Alula/pull/95")
        let known = PullRequest(
            number: 90, repo: "bitdan/Alula", url: "https://github.com/bitdan/Alula/pull/90", title: "会话列表里显示 PR",
            state: .open, added: 662, deleted: 107
        )
        return PullRequests(pulls: [latest, known], more: false)
    }

    private static func startOptions() -> StartOptions {
        let opus = Model(id: "opus", name: "Opus", detail: "适合复杂的工作", efforts: [high])
        let claude = AgentOptions(
            id: "claude",
            isMissing: false,
            options: ModelOptions(models: [opus], model: "opus", effort: "high"),
            modes: [usual, fullAuto],
            mode: "default"
        )
        let antigravity = AgentOptions(
            id: "antigravity", isMissing: true, options: ModelOptions(models: [], model: nil, effort: nil), modes: [], mode: "",
            help: "WORK-PC 上找不到 Antigravity，请在那台电脑上安装。"
        )
        return StartOptions(projects: [project], agents: [claude, antigravity], agent: "claude", canUseWorktree: true, canUseImages: true, canUseIssues: true, canReuse: true)
    }

    private static func modelOptions() -> ModelOptions {
        let opus = Model(id: "opus", name: "Opus", detail: "适合复杂的工作", efforts: [Effort(id: "medium", name: "中"), high])
        let haiku = Model(id: "haiku", name: "Haiku", detail: "最快", efforts: [])
        return ModelOptions(models: [opus, haiku], model: "opus", effort: "high")
    }

    private static func answers() -> [String: Check] {
        let all = EntriesUpdate(gen: "g3", rev: 110, reset: true, more: true, entries: [asked, answered, tested, finished], append: [])
        let changed = EntriesUpdate(gen: "g3", rev: 110, reset: false, more: false, entries: [tested, finished], append: [])
        let full = buildFailure(detail: "error[E0308]: mismatched types\n（完整输出）", cut: nil)
        let top = [Project(path: #"C:\Users\me"#, name: "me"), Project(path: #"F:\"#, name: "F:")]
        var checks: [String: Check] = [:]
        checks["配对成功"] = answer(.operate, decodePaired)
        checks["打招呼的答复"] = answer(hello(), decodeHello)
        checks["没有缓存，整段重来"] = answer(all, decodeEntries)
        checks["只补变过的"] = answer(changed, decodeEntries)
        checks["更早的条目，输出被截断"] = answer(EarlierEntries(entries: [built], more: false), decodeEarlier)
        checks["全文"] = answer(full, decodeFullEntry)
        checks["发消息的结果：sent"] = answer(.sent, decodeSentAs)
        checks["发消息的结果：queued"] = answer(.queued, decodeSentAs)
        checks["发消息的结果：held"] = answer(.held, decodeSentAs)
        checks["发消息的结果：steered"] = answer(.steered, decodeSentAs)
        checks["收下了，还差一些"] = answer(6, decodeHave)
        checks["切换好了"] = answer("bypassPermissions", decodeModeSet)
        checks["能换的模型"] = answer(modelOptions(), decodeModelOptions)
        checks["新建时能选的"] = answer(startOptions(), decodeStartOptions)
        checks["最上面一层"] = answer(Folders(path: nil, parent: nil, folders: top, more: false), decodeFolders)
        checks["里面的文件夹"] =
            answer(Folders(path: #"F:\project"#, parent: #"F:\"#, folders: [project], more: false), decodeFolders)
        checks["建好了"] = answer("s8", decodeStarted)
        checks["换好了，是新的一段"] = answer("s9", decodeStarted)
        checks["分叉好了"] = answer("s10", decodeStarted)
        checks["已归档的"] = answer(archive(), decodeArchive)
        checks["已归档的会话预览"] = answer(ArchivePreview(messages: [
            .init(role: .user, text: "写说明"), .init(role: .agent, text: "已完成"),
        ], more: false), decodeArchivePreview)
        let short = QuotaWindow(name: "5 小时", left: 62, resets: 1_798_016_400_000)
        let quotas = [
            Quota(agent: "claude", windows: [short, QuotaWindow(name: "每周", left: 84)]),
            Quota(agent: "codex", windows: [QuotaWindow(name: "每周", left: 85, resets: 1_798_300_800_000)]),
        ]
        checks["剩下的额度，最紧的在前"] = answer(quotas, decodeQuotas)
        checks["改过的文件，和分支比的"] = answer(compared(), decodeChanges)
        checks["改过的文件，会话记下的"] = answer(noted(), decodeChanges)
        let diff = "@@ -1,2 +1,2 @@\n fn login() {\n-    once();\n+    retry();\n"
        checks["差异"] = answer(FileContent(path: "src/login.rs", text: diff), decodeDiff)
        checks["差异看不了"] = answer(FileContent(path: "assets/logo.png", text: "", unseen: .binary), decodeDiff)
        checks["文件的内容"] = answer(FileContent(path: "src/login.rs", text: "fn login() {\n    retry();\n}\n"), decodeFile)
        checks["文件只有开头一段"] = answer(FileContent(path: "big.log", text: "first line\n", cut: 9_000_000), decodeFile)
        checks["图片文件预览"] = answer(FileContent(path: "assets/logo.png", text: "", unseen: .binary, preview: "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="), decodeFile)
        checks["文件是二进制的"] = answer(FileContent(path: "assets/logo.png", text: "", unseen: .binary), decodeFile)
        let written = TaskOutput(task: "3", mark: "9f2c61d0", command: "npm run dev", output: "ready in 420 ms\nGET / 200", isCut: true)
        checks["输出的末尾"] = answer(written) { decodeTaskOutput($0) }
        checks["输出没有变"] = answer(written) { decodeTaskOutput($0, known: written) }
        checks["还没有输出，命令太长"] =
            answer(TaskOutput(task: "5", mark: "00aa", command: "node build.js", isCommandCut: true, output: "")) { decodeTaskOutput($0) }
        checks["输出读不了"] = answer(TaskOutput(task: "1", mark: "77e0", output: "", isUnreadable: true)) { decodeTaskOutput($0) }
        checks["开过的 PR，新的在前"] = answer(pulls(), decodePulls)
        checks["回到列表里了"] = answer("s11", decodeStarted)
        checks["下载进度"] = answer(DesktopUpdate(current: "0.4.0", target: "0.4.1", state: "downloading", progress: "30", notes: ""), decodeDesktopUpdate)
        return checks.merging(FinishExamples.answers()) { one, _ in one }.merging(IssueExamples.answers()) { one, _ in one }
            .merging(ScheduleExamples.answers()) { one, _ in one }
            .merging(TransferExamples.answers()) { one, _ in one }
            .merging(PictureExamples.answers()) { one, _ in one }
    }

    @Test func understandsEveryExample() throws {
        let examples = try Examples.messages().filter { $0.from == "computer" }
        let answers = Self.answers()
        let messages = Self.messages.merging(FinishExamples.messages) { one, _ in one }.merging(TransferExamples.messages) { one, _ in one }
            .merging(PictureExamples.messages) { one, _ in one }
        #expect(
            examples.map(\.name).sorted() == (Array(messages.keys) + Array(answers.keys)).sorted(),
            "Examples without a test, or the other way round"
        )
        for example in examples {
            let decoded = decodeMessage(example.message)
            if let check = answers[example.name] {
                guard case .response(let id, .success(let data)) = decoded else {
                    Issue.record("\(example.name): \(decoded)")
                    continue
                }
                #expect(id == JSONValue?(example.message).fields["id"].text)
                #expect(check(data), "\(example.name): \(String(describing: data))")
            } else {
                #expect(decoded == messages[example.name], "\(example.name)")
            }
        }
    }

    @Test func downgradesWhatItDoesNotKnow() throws {
        #expect(try decodeMessage(json(#"{"t":"event","event":"new"}"#)) == .unknown)
        #expect(try decodeMessage(json(#"{"t":"new"}"#)) == .unknown)
        #expect(
            try decodeMessage(json(#"{"t":"res","id":"1","ok":false,"error":{"code":"new_code"}}"#)) == Self.failed("1", .failed)
        )
        #expect(try decodeMessage(json(#"{"t":"event","event":"access","data":{"access":"root"}}"#)) == .accessChanged(.read))
        #expect(try decodeMessage(json(#"{"t":"event","event":"bye","data":{"reason":"new"}}"#)) == .bye(nil))
        #expect(try decodeSentAs(json(#"{"as":"new"}"#)) == .queued)

        let entry = try decodeFullEntry(json(#"{"entry":{"kind":"tool","tool":{"state":"new","format":"new"}}}"#))
        #expect(entry.tool == ToolDetail(title: "", result: "", state: .ok, detail: "", format: .output, cut: nil))

        #expect(decodeFile(try json(#"{"path":"a","why":"new"}"#)).unseen == .other)
        #expect(decodeChanges(try json(#"{"files":[{"change":"new"}]}"#)).files.first?.change == .update)

        let progress = decodeProgress(try json(#"{"plan":[{"state":"new"}],"agents":[{"state":"new"}],"tasks":[{"state":"new"}]}"#))
        #expect(progress.plan.first?.state == .pending)
        #expect(progress.agents.first?.state == .done)
        #expect(progress.tasks.first?.state == .unknown)
        let pull = try #require(decodePulls(try json(#"{"pulls":[{"state":"new"}]}"#)).pulls.first)
        #expect(pull.state == nil)
        #expect(decodeStop(try json(#"{"stop":{"why":"new"}}"#)) == Stop(why: .other, code: "new"))
        #expect(decodeStop(try json(#"{"stop":{}}"#)) == Stop(why: .other, code: ""))
        let detail = decodePullDetail(try json(#"{"checks":[{"state":"new"}],"opinions":[{"verdict":"new"}]}"#))
        #expect(detail.checks.first?.state == .running)
        #expect(detail.reviews.count == 1 && detail.reviews[0].verdict == nil)
        #expect(decodeSession(try json(#"{"pulls":{"count":3,"state":"new"}}"#)).pulls == PullSummary(count: 3, state: nil))
        #expect(decodeSession(try json(#"{"pulls":{"count":0,"state":"open"}}"#)).pulls == nil)

        let changed = """
            {"t":"event","event":"sessions","data":{"changed":[{"state":"new","cards":[
            {"id":"c1","kind":"new","text":"x","decisions":["allow"],"remember":"always"},
            {"id":"c2","kind":"files","files":[{"change":"new"}],"decisions":["new","deny"],"remember":"new"}]}]}}
            """
        guard case .sessions(let sessions, _) = try decodeMessage(json(changed)) else {
            Issue.record("Not a sessions event")
            return
        }
        let decoded = try #require(sessions.first)
        #expect(decoded.state == .idle)
        let file = FileChange(path: "", change: .update, diff: "", cut: nil)
        #expect(decoded.cards == [
            Card(id: "c1", decisions: [], remember: nil, content: .computer(text: "")),
            Card(id: "c2", decisions: [.deny], remember: nil, content: .files(reason: "", files: [file])),
        ])
    }

    @Test func showsTransfersItDoesNotKnow() throws {
        let sent = decodeTransferItem(try json(#"{"item":"1","from":{"kind":"new"},"state":"new","why":"no_space","size":-1}"#))
        #expect(sent.from == .device(id: "", name: ""))
        #expect(sent.content == .unknown)
        #expect(sent.state == .unknown)
        #expect(sent.loss == nil)
        #expect(decodeTransferItem(try json(#"{"state":"failed","why":"new"}"#)).loss == .other)
    }

    @Test func readsOptionalArchivePreview() throws {
        let archive = decodeArchive(try json(#"{"sessions":[{"record":"old"},{"record":"new","summary":"Done","preview":true}]}"#))
        #expect(archive.sessions.map(\.preview) == [false, true])
        #expect(archive.sessions.map(\.summary) == [nil, "Done"])
        let preview = decodeArchivePreview(try json(#"{"messages":[{"role":"user","text":"Hi"},{"role":"tool","text":"skip"},{"role":"agent","text":"Hello"},{"role":"agent","text":""}],"more":true}"#))
        #expect(preview.messages.map(\.role) == [.user, .agent])
        #expect(preview.messages.map(\.text) == ["Hi", "Hello"])
        #expect(preview.more)
    }

    @Test func omittedCapabilitiesAreDisabled() throws {
        let hello = try decodeHello(json(#"{"protocol":3,"sessions":[{"id":"s1"}]}"#))
        #expect(hello.images == nil)
        #expect(hello.addresses == nil)
        #expect(!hello.present)
        let session = try #require(hello.sessions.first)
        #expect(session.model == nil)
        #expect(session.project == nil)
        #expect(session.abilities.isEmpty)
        #expect(!hello.canSeeArchive)
        #expect(!hello.canSeeFiles)
        #expect(!hello.canSeeProgress)
        #expect(!hello.canFinish)
        #expect(hello.transfer == nil)
        #expect(session.pulls == nil)
        #expect(!decodeStartOptions(try json("{}")).canUseWorktree)
        let agents = decodeStartOptions(try json(#"{"agents":[{"id":"codex","missing":true,"help":"npm i -g codex"},{"id":"claude","missing":true},{"id":"x","help":1}]}"#)).agents
        #expect(agents.map(\.help) == ["npm i -g codex", "", ""])
    }

    @Test func neverFails() throws {
        for text in ["null", "1", "\"x\"", "[]", "{}", #"{"t":1}"#] {
            #expect(try decodeMessage(json(text)) == .unknown, "\(text)")
        }
        _ = try decodeMessage(
            json(#"{"t":"event","event":"sessions","data":{"changed":[null,{"cards":[3],"queue":{},"can":1}],"removed":[1]}}"#)
        )
        _ = try decodeMessage(
            json(#"{"t":"event","event":"entries","data":{"entries":[1,{"tool":2,"kind":"tool"}],"append":[null]}}"#)
        )
        _ = decodeTaskOutput(try json(#"{"same":true}"#))
        _ = try decodeMessage(
            json(#"{"t":"event","event":"progress","data":{"plan":[1],"agents":{},"tasks":[null,{"id":2,"exit":"x"}]}}"#)
        )
        _ = decodeArchive(try json(#"{"sessions":[null,{"record":1,"project":[],"can":[2,"new"]}],"more":1}"#))
        for data in [nil, .null, .array([.number(1)]), .object([:])] as [JSONValue?] {
            _ = (decodePaired(data), decodeHello(data), decodeEntries(data), decodeEarlier(data), decodeFullEntry(data))
            _ = (decodeHave(data), decodeSentAs(data), decodeModeSet(data), decodeModelOptions(data))
            _ = (decodeStartOptions(data), decodeFolders(data), decodeStarted(data), decodeArchive(data), decodeQuotas(data))
            _ = (decodeStop(data), decodePullReady(data), decodePullWords(data), decodeCreated(data), decodePullDetail(data))
            _ = (decodeHandOver(data), decodeReverted(data), decodeTreeCheck(data), decodeTransferPage(data), decodeTransferred(data))
            _ = (decodeChanges(data), decodeDiff(data), decodeFile(data), decodeProgress(data), decodePulls(data), decodeTaskOutput(data))
        }
    }

    @Test func readsNumbersAlike() throws {
        func have(_ number: String) throws -> Int64 { decodeHave(try json(#"{"have":\#(number)}"#)) }
        #expect(try have("1798012860000") == 1_798_012_860_000)
        #expect(try have("42.9") == 42)
        #expect(try have("1.2e3") == 1200)
        #expect(try have("1e300") == 0)
        #expect(try have("\"5\"") == 0)
        #expect(try have("true") == 0)
    }
}
