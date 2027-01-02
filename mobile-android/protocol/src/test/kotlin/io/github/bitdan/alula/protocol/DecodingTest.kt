package io.github.bitdan.alula.protocol

import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonNull
import org.junit.Assert.assertEquals
import org.junit.Test

/** Every example from the computer, and what it has to become in both apps. */
class DecodingTest {
    @Test
    fun archivedSummariesAndReadOnlyPreview() {
        val archive = decodeArchive(json("""{"sessions":[{"summary":"done","preview":true},{}]}"""))
        assertEquals(listOf("done", null), archive.sessions.map { it.summary })
        assertEquals(listOf(true, false), archive.sessions.map { it.preview })
        val data = json("""{"messages":[{"role":"user","text":"go"},{"role":"tool","text":"skip"},
            {"role":"agent","text":" "},{"role":"agent","text":"done"}],"more":true}""")
        assertEquals(ArchivePreview(listOf(ArchiveMessage(true, "go"), ArchiveMessage(false, "done")), true), decodeArchivePreview(data))
    }

    @Test
    fun validatesTheWholeBatchBeforeDelivery() {
        val event = """{"t":"event","event":"future"}"""
        fun batch(items: String) = json("""{"t":"batch","messages":[$items]}""")
        fun limit(value: String) = decodeHello(json("""{"capabilities":{"eventBatch":$value}}""")).batchLimit
        assertEquals(1, decodeHello(null).batchLimit)
        for (invalid in listOf("0", "-1", "2.5", "33", "true", "\"2\"")) assertEquals(1, limit(invalid))
        assertEquals(2, decodeMessages(batch("$event,$event"), true, limit("2"))?.size)
        assertEquals(null, decodeMessages(batch("$event,$event"), true, 1))
        assertEquals(null, decodeMessages(batch("$event,$event,$event"), true, 2))
        assertEquals(32, decodeMessages(batch(List(32) { event }.joinToString()), true)?.size)
        assertEquals(null, decodeMessages(batch(List(33) { event }.joinToString()), true))
        assertEquals(null, decodeMessages(batch("$event,$event"), false))
        for (kind in listOf("res", "batch", "req")) {
            assertEquals(null, decodeMessages(batch("""$event,{"t":"$kind"}"""), true))
        }
    }

    @Test
    fun acceptsOnlySafePositiveTransferSequences() {
        for (invalid in listOf("0", "-1", "1.5", "\"1\"", "9007199254740992")) {
            assertEquals(null, decodeTransferItem(json("""{"seq":$invalid}""")).seq)
        }
        assertEquals(9_007_199_254_740_991L, decodeTransferItem(json("""{"seq":9007199254740991}""")).seq)
    }

    private val plan = PermissionMode("plan", "规划", false)
    private val usual = PermissionMode("default", "默认", false)
    private val fullAuto = PermissionMode("bypassPermissions", "全自动", true)
    private val session = Session(
        id = "s7",
        record = "claude:3f0c2a9e-0000-4000-8000-000000000001",
        title = "修登录超时",
        agent = "claude",
        folder = "Winc",
        project = null,
        branch = "fix/login",
        state = SessionState.Asking,
        since = 1798012800000,
        touched = 1798012860000,
        mode = "default",
        fullAuto = false,
        modes = listOf(plan, usual, fullAuto),
        model = "Opus",
        effort = "高",
        carry = listOf("codex"),
        canSteer = true,
        fork = ForkScope.Any,
        queue = listOf(QueuedMessage("跑一下测试", "req-queued", null)),
        held = false,
        cards = emptyList(),
        muted = false,
        abilities = setOf(Ability.ForkAll, Ability.Pin, Ability.Rename, Ability.Archive, Ability.Delete),
        pinned = true,
    )

    private val asked = Entry("e40", 40, 107, EntryKind.User, "登录为什么会超时？", null, "req-message-send", null, null, null, canRevert = true)
    private val answered = Entry("e41", 41, 108, EntryKind.Agent, "找到原因了：**重试**没有上限。", null, null, null, null, null)
    private val tested = Entry(
        "e42", 42, 109, EntryKind.Tool, "", null, null,
        ToolDetail("$ cargo test", "退出码 0", ToolState.Ok, "test result: ok. 12 passed", ToolFormat.Output, null), null, null,
    )
    private val finished = Entry("e43", 43, 110, EntryKind.Agent, "改好了。", null, null, null, 42000, Tokens(18200, 640), 1798012860000)
    private val built = Entry(
        "e39", 39, 90, EntryKind.Tool, "", null, null,
        ToolDetail("$ cargo build", "退出码 101", ToolState.Failed, "error[E0308]: mismatched types", ToolFormat.Output, 734003), null, null,
    )
    private val high = Effort("high", "高")
    private val project = Project("F:\\project\\Winc", "Winc")

    private val server = BackgroundTask("3", "npm run dev", TaskState.Running, 1798012820000, null, null, null, isStopping = false, stopError = null)
    private val written = TaskOutput("3", "9f2c61d0", "npm run dev", false, "ready in 420 ms\nGET / 200", isCut = true, isUnreadable = false)

    private fun done(id: String) = ComputerMessage.Response(id, Outcome.Success(json("{}")))

    private fun failed(id: String, code: ErrorCode, min: Long? = null, max: Long? = null) =
        ComputerMessage.Response(id, Outcome.Failure(RemoteError(code, min, max)))

    private fun entries(
        rev: Long,
        gen: String = "g3",
        reset: Boolean = false,
        more: Boolean = false,
        entry: Entry? = null,
        append: EntryAppend? = null,
    ) = ComputerMessage.Entries("s7", EntriesUpdate(gen, rev, reset, more, listOfNotNull(entry), listOfNotNull(append)))

    private fun card(content: CardContent, id: String, vararg decisions: Decision, remember: Remember? = null) =
        ComputerMessage.Sessions(listOf(session.copy(cards = listOf(Card(id, decisions.toList(), remember, content)))), emptyList())

    /** Events, refusals and answers without content. */
    private val messages: Map<String, ComputerMessage> = mapOf(
        "配对失败" to failed("req-pair", ErrorCode.PairFailed),
        "没有共同的版本" to failed("req-hello", ErrorCode.UnsupportedVersion, 3, 3),
        "没配对或已撤销" to failed("req-hello", ErrorCode.NotPaired),
        "保持连接的答复" to done("req-ping"),
        "离开电脑了" to ComputerMessage.PresentChanged(false),
        "地址变了" to ComputerMessage.AddressesChanged(listOf("192.168.1.31:27866", "100.101.2.3:27866")),
        "权限改了" to ComputerMessage.AccessChanged(Access.FullAuto),
        "断开：quit" to ComputerMessage.Bye(ByeReason.Quit),
        "断开：disabled" to ComputerMessage.Bye(ByeReason.Disabled),
        "断开：revoked" to ComputerMessage.Bye(ByeReason.Revoked),
        "断开：replaced" to ComputerMessage.Bye(ByeReason.Replaced),
        "流式回答：接在后面" to entries(111, append = EntryAppend("e43", 110, 111, "再补一个测试。", "", null, null)),
        "新条目" to entries(112, entry = Entry("e44", 44, 112, EntryKind.Note, "已停止", null, null, null, null, null)),
        "正在运行的工具" to entries(
            113,
            entry = Entry(
                "e45", 45, 113, EntryKind.Tool, "", null, null,
                ToolDetail("$ cargo test", "", ToolState.Running, "Compiling\n", ToolFormat.Output, null), null, null,
            ),
        ),
        "工具的输出也能接着送" to entries(114, append = EntryAppend("e45", 113, 114, "", "running 12 tests\n", null, null)),
        "超过上限以后只有大小变" to entries(115, append = EntryAppend("e45", 114, 115, "", "", null, 20480)),
        "回退之后换了一串" to entries(116, gen = "g4", reset = true, more = true, entry = asked.copy(rev = 116, canRevert = false)),
        "不认识的条目按说明文字显示" to
            entries(117, gen = "g4", entry = Entry("e41", 41, 117, EntryKind.Note, "新版本才有的内容", null, null, null, null, null)),
        "关上了" to done("req-session-close"),
        "会话不在了" to failed("req-session-open", ErrorCode.NotFound),
        "这家 Agent 不能追加" to failed("req-message-send", ErrorCode.NotPossible),
        "要在电脑上先确认" to failed("req-message-send", ErrorCode.NeedsComputer),
        "Agent 启动不了" to failed("req-message-send", ErrorCode.Failed),
        "图片没传完或已经丢掉" to failed("req-message-image", ErrorCode.ImageMissing),
        "停下了" to done("req-turn-stop"),
        "放行了" to done("req-queue-next"),
        "没有停着的消息" to failed("req-queue-next", ErrorCode.NotPossible),
        "设备没有全自动的权限" to failed("req-mode-set", ErrorCode.Forbidden),
        "换好了" to done("req-model-set"),
        "记下了" to done("req-session-seen"),
        "静音了" to done("req-session-mute"),
        "收藏了" to done("req-session-pin"),
        "还有后台任务在跑，没有归档" to failed("req-session-archive", ErrorCode.BackgroundRunning),
        "正在回答，不能归档" to failed("req-session-archive", ErrorCode.NotPossible),
        "没删成" to failed("req-session-delete-2", ErrorCode.Failed),
        "没有这个请求" to failed("req-future", ErrorCode.UnknownOp),
        "参数不对" to failed("req-turn-stop", ErrorCode.BadRequest),
        "运行命令" to card(
            CardContent.Command("cargo test --workspace", "F:/project/Winc", ""),
            "c12", Decision.Allow, Decision.AllowRemember, Decision.Deny, remember = Remember.Always,
        ),
        "改文件" to card(
            CardContent.Files(
                "",
                listOf(
                    FileChange("src/login.rs", ChangeKind.Update, "@@ -1 +1 @@\n-retry()\n+retry(3)\n", null),
                    FileChange("src/big.rs", ChangeKind.Add, "@@ -0,0 +1 @@\n+…\n", 90210),
                ),
            ),
            "c13", Decision.Allow, Decision.AllowRemember, Decision.Deny, remember = Remember.Session,
        ),
        "额外权限" to card(
            CardContent.Permissions("下载依赖", listOf(PermissionRequest("network", null), PermissionRequest("write", "C:/temp"))),
            "c14", Decision.Allow, Decision.Deny, Decision.Cancel,
        ),
        "别的工具" to card(CardContent.Tool("WebFetch", "https://example.com"), "c15", Decision.Allow, Decision.Deny),
        "交给 Codex" to card(
            CardContent.Delegation("补测试", "给登录重试补单元测试", "F:/project/Winc", true, "auto"),
            "c16", Decision.Allow, Decision.Deny,
        ),
        "运行准备命令" to ComputerMessage.Sessions(
            listOf(
                session.copy(
                    record = null,
                    branch = null,
                    since = null,
                    state = SessionState.Asking,
                    cards = listOf(
                        Card("c21", listOf(Decision.Allow, Decision.Deny), null, CardContent.Setup("npm ci && npm run build", ".", "F:/project/Winc", listOf("CI=1"))),
                    ),
                ),
            ),
            emptyList(),
        ),
        "改了文件的工具" to ComputerMessage.Entries(
            "s7",
            EntriesUpdate(
                "g3",
                114,
                reset = false,
                more = false,
                entries = listOf(
                    Entry(
                        "e46", 46, 114, EntryKind.Tool, "", null, null,
                        ToolDetail("修改 src/login.rs", "+1 −1", ToolState.Ok, "@@ -2 +2 @@\n-    once();\n+    retry();", ToolFormat.Diff, null, "src/login.rs"),
                        null, null,
                    ),
                ),
                append = emptyList(),
            ),
        ),
        "文件不在，或者不在会话的目录里" to failed("req-file-read", ErrorCode.NotFound),
        "计划" to card(CardContent.Plan("1. 加上限\n2. 补测试"), "c17", Decision.Allow, Decision.Deny),
        "提问" to card(
            CardContent.Questions(
                listOf(Question("范围", "要改哪些？", listOf(QuestionOption("登录", "只改登录"), QuestionOption("全部", "")), true, true)),
            ),
            "c18",
        ),
        "放不下，只能在电脑上答" to card(CardContent.Computer("内容太长，请到电脑上处理"), "c19"),
        "不认识的卡片，不给按钮" to card(CardContent.Computer(""), "c20"),
        "答复生效" to done("req-card-answer"),
        "已经处理过" to failed("req-card-answer", ErrorCode.AlreadyHandled),
        "停止以后，排队的消息停着" to
            ComputerMessage.Sessions(listOf(session.copy(state = SessionState.Idle, since = null, held = true)), emptyList()),
        "卡片没了，会话移除" to
            ComputerMessage.Sessions(listOf(session.copy(state = SessionState.Running, queue = emptyList())), listOf("s3")),
        "开过 PR" to ComputerMessage.Sessions(
            session.copy(state = SessionState.Idle, since = null, queue = emptyList()).let { idle ->
                listOf(idle.copy(pulls = PullSummary(2, PullState.Open)), idle.copy(id = "s8", record = "codex:77e0", pulls = PullSummary(1, null)))
            },
            emptyList(),
        ),
        "列表里的一行：计划做到第几步" to ComputerMessage.Sessions(
            listOf(session.copy(state = SessionState.Running, queue = emptyList(), brief = Brief("推送分支", 4, 5))),
            emptyList(),
        ),
        "列表里的一行：最后一段回答的开头" to ComputerMessage.Sessions(
            listOf(session.copy(state = SessionState.Done, since = null, queue = emptyList(), brief = Brief("四份已改好，还没提交。"))),
            emptyList(),
        ),
        "进度" to ComputerMessage.Progress(
            "s7",
            SessionProgress(
                plan = listOf(PlanStep("查超时在哪里", StepState.Done), PlanStep("加上重试", StepState.Active), PlanStep("补测试", StepState.Pending)),
                agents = listOf(
                    Subagent("看测试怎么写的", TaskState.Done, 1798012800000, 8200),
                    Subagent("找出全部调用", TaskState.Running, 1798012810000, null),
                    Subagent("查旧的提交", TaskState.Failed, 1798012811000, 500),
                ),
                tasks = listOf(
                    server.copy(isStopping = true),
                    server.copy(id = "4", title = "cargo watch", since = 1798012830000, stopError = "没能停止：no such task"),
                    server.copy(id = "2", title = "cargo build", state = TaskState.Failed, since = 1798012700000, took = 61000, exit = 101),
                    server.copy(id = "1", title = "监视日志", state = TaskState.Interrupted, since = 1798012600000, took = 5000, error = "connection lost"),
                ),
                more = false,
            ),
        ),
        "还没有进度" to ComputerMessage.Progress("s7", SessionProgress(emptyList(), emptyList(), emptyList(), false)),
        "后台任务不在了" to failed("req-task-output", ErrorCode.NotFound),
        "请 Agent 停止了" to done("req-task-stop"),
        "后台任务已经结束" to failed("req-task-stop", ErrorCode.AlreadyHandled),
        "有后台任务在跑" to
            ComputerMessage.Sessions(listOf(session.copy(state = SessionState.Idle, since = null, queue = emptyList(), background = true)), emptyList()),
    ) + FinishExamples.messages + TransferExamples.messages + PictureExamples.messages

    /** Answers with content, which only the one who asked can read. */
    private val answers: Map<String, Answer<*>> = mapOf(
        "配对成功" to Answer(Access.Operate, ::decodePaired),
        "打招呼的答复" to Answer(
            Hello(
                protocol = 3,
                batchLimit = 32,
                protobufAppend = true,
                zstd = true,
                epoch = "b1f0",
                access = Access.Operate,
                computer = ComputerInfo("WORK-PC", "0.3.1030", "windows"),
                addresses = listOf("192.168.1.20:27866", "[fd00::5]:27866"),
                present = true,
                images = ImageLimits(6, 2097152),
                sessions = listOf(
                    session.copy(
                        state = SessionState.Running,
                        project = project,
                        abilities = session.abilities + setOf(Ability.OpenPull, Ability.Revert, Ability.RemoveTree),
                    ),
                ),
                canSeeArchive = true,
                canSeeFiles = true,
                canSeeProgress = true,
                canFinish = true,
                transfer = TransferLimits(2_147_483_648, 65_536, 8_388_608),
            ),
            ::decodeHello,
        ),
        "没有缓存，整段重来" to
            Answer(EntriesUpdate("g3", 110, true, true, listOf(asked, answered, tested, finished), emptyList()), ::decodeEntries),
        "只补变过的" to Answer(EntriesUpdate("g3", 110, false, false, listOf(tested, finished), emptyList()), ::decodeEntries),
        "更早的条目，输出被截断" to Answer(EarlierEntries(listOf(built), false), ::decodeEarlier),
        "全文" to Answer(
            built.copy(tool = built.tool?.copy(detail = "error[E0308]: mismatched types\n（完整输出）", cut = null)),
            ::decodeFullEntry,
        ),
        "发消息的结果：sent" to Answer(SentAs.Sent, ::decodeSentAs),
        "发消息的结果：queued" to Answer(SentAs.Queued, ::decodeSentAs),
        "发消息的结果：held" to Answer(SentAs.Held, ::decodeSentAs),
        "发消息的结果：steered" to Answer(SentAs.Steered, ::decodeSentAs),
        "收下了，还差一些" to Answer(6L, ::decodeHave),
        "切换好了" to Answer("bypassPermissions", ::decodeModeSet),
        "能换的模型" to Answer(
            ModelOptions(
                listOf(
                    Model("opus", "Opus", "适合复杂的工作", listOf(Effort("medium", "中"), high)),
                    Model("haiku", "Haiku", "最快", emptyList()),
                ),
                "opus",
                "high",
            ),
            ::decodeModelOptions,
        ),
        "新建时能选的" to Answer(
            StartOptions(
                projects = listOf(project),
                agents = listOf(
                    AgentOptions(
                        id = "claude",
                        isMissing = false,
                        options = ModelOptions(listOf(Model("opus", "Opus", "适合复杂的工作", listOf(high))), "opus", "high"),
                        modes = listOf(usual, fullAuto),
                        mode = "default",
                    ),
                    AgentOptions("antigravity", true, ModelOptions(emptyList(), null, null), emptyList(), "", help = "WORK-PC 上找不到 Antigravity，请在那台电脑上安装。"),
                ),
                agent = "claude",
                canUseWorktree = true,
                canUseImages = true,
                canUseIssues = true,
                canReuse = true,
            ),
            ::decodeStartOptions,
        ),
        "最上面一层" to
            Answer(Folders(null, null, listOf(Project("C:\\Users\\me", "me"), Project("F:\\", "F:")), false), ::decodeFolders),
        "里面的文件夹" to Answer(Folders("F:\\project", "F:\\", listOf(project), false), ::decodeFolders),
        "建好了" to Answer("s8", ::decodeStarted),
        "换好了，是新的一段" to Answer("s9", ::decodeStarted),
        "分叉好了" to Answer("s10", ::decodeStarted),
        "剩下的额度，最紧的在前" to Answer(
            listOf(
                Quota("claude", listOf(QuotaWindow("5 小时", 62, 1798016400000), QuotaWindow("每周", 84, null))),
                Quota("codex", listOf(QuotaWindow("每周", 85, 1798300800000))),
            ),
            ::decodeQuotas,
        ),
        "已归档的会话预览" to Answer(
            ArchivePreview(listOf(ArchiveMessage(true, "写说明"), ArchiveMessage(false, "已完成")), false),
            ::decodeArchivePreview,
        ),
        "已归档的" to Answer(
            Archive(
                listOf(
                    ArchivedSession(
                        "claude:9a1b2c3d-0000-4000-8000-000000000002", "升级依赖", "claude", "Winc", project, "chore/deps", 1797012860000,
                        setOf(Ability.Delete),
                    ),
                    ArchivedSession(
                        "codex:77e0", "写说明", "codex", "site", Project("F:\\project\\site", "site"), null, 0,
                        setOf(Ability.Delete, Ability.DeleteForever),
                    ),
                ),
                false,
            ),
            ::decodeArchive,
        ),
        "改过的文件，和分支比的" to Answer(
            Changes(
                "main",
                listOf(
                    ChangedFile("assets/logo.png", null, ChangeKind.Add, null, null, isGuess = false, isOutside = false),
                    ChangedFile("src/login.rs", null, ChangeKind.Update, 12, 3, isGuess = false, isOutside = false),
                    ChangedFile("src/retry.rs", "src/again.rs", ChangeKind.Update, 1, 1, isGuess = false, isOutside = false),
                ),
                false,
            ),
            ::decodeChanges,
        ),
        "改过的文件，会话记下的" to Answer(
            Changes(
                null,
                listOf(
                    ChangedFile("src/old.rs", null, ChangeKind.Delete, 0, 40, isGuess = true, isOutside = false),
                    ChangedFile("C:\\Users\\me\\notes.md", null, ChangeKind.Update, 1, 0, isGuess = false, isOutside = true),
                ),
                false,
            ),
            ::decodeChanges,
        ),
        "差异" to
            Answer(FileContent("src/login.rs", "@@ -1,2 +1,2 @@\n fn login() {\n-    once();\n+    retry();\n", null, null), ::decodeDiff),
        "差异看不了" to Answer(FileContent("assets/logo.png", "", null, Unseen.Binary), ::decodeDiff),
        "文件的内容" to Answer(FileContent("src/login.rs", "fn login() {\n    retry();\n}\n", null, null), ::decodeFile),
        "文件只有开头一段" to Answer(FileContent("big.log", "first line\n", 9000000, null), ::decodeFile),
        "图片文件预览" to Answer(FileContent("assets/logo.png", "", null, Unseen.Binary, "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mNk+A8AAQUBAScY42YAAAAASUVORK5CYII="), ::decodeFile),
        "文件是二进制的" to Answer(FileContent("assets/logo.png", "", null, Unseen.Binary), ::decodeFile),
        "输出的末尾" to Answer(written) { decodeTaskOutput(it) },
        "输出没有变" to Answer(written) { decodeTaskOutput(it, written) },
        "还没有输出，命令太长" to
            Answer(TaskOutput("5", "00aa", "node build.js", true, "", isCut = false, isUnreadable = false)) { decodeTaskOutput(it) },
        "输出读不了" to Answer(TaskOutput("1", "77e0", null, false, "", isCut = false, isUnreadable = true)) { decodeTaskOutput(it) },
        "开过的 PR，新的在前" to Answer(
            PullRequests(
                listOf(
                    PullRequest(95, "bitdan/Alula", "https://github.com/bitdan/Alula/pull/95", null, null, null, null),
                    PullRequest(90, "bitdan/Alula", "https://github.com/bitdan/Alula/pull/90", "会话列表里显示 PR", PullState.Open, 662, 107),
                ),
                false,
            ),
            ::decodePulls,
        ),
        "回到列表里了" to Answer("s11", ::decodeStarted),
        "下载进度" to Answer(DesktopUpdate("0.4.0", "0.4.1", "downloading", "30", ""), ::decodeDesktopUpdate),
    ) + FinishExamples.answers + IssueExamples.answers + ScheduleExamples.answers + TransferExamples.answers + PictureExamples.answers

    @Test
    fun understandsEveryExample() {
        val examples = Examples.messages.filter { it.from == "computer" }
        assertEquals("Examples without a test, or the other way round", examples.map { it.name }.sorted(), (messages.keys + answers.keys).sorted())
        for (example in examples) {
            val decoded = decodeMessage(example.message)
            val answer = answers[example.name]
            if (answer == null) {
                assertEquals(example.name, messages[example.name], decoded)
            } else {
                val response = decoded as ComputerMessage.Response
                assertEquals(example.name, example.message["id"].text(), response.id)
                answer.check(example.name, (response.outcome as Outcome.Success).data)
            }
        }
    }

    @Test
    fun downgradesWhatItDoesNotKnow() {
        assertEquals(ComputerMessage.Unknown, decodeMessage(json("""{"t":"event","event":"new"}""")))
        assertEquals(ComputerMessage.Unknown, decodeMessage(json("""{"t":"new"}""")))
        assertEquals(failed("1", ErrorCode.Failed), decodeMessage(json("""{"t":"res","id":"1","ok":false,"error":{"code":"new_code"}}""")))
        assertEquals(
            ComputerMessage.AccessChanged(Access.Read),
            decodeMessage(json("""{"t":"event","event":"access","data":{"access":"root"}}""")),
        )
        assertEquals(ComputerMessage.Bye(null), decodeMessage(json("""{"t":"event","event":"bye","data":{"reason":"new"}}""")))
        assertEquals(SentAs.Queued, decodeSentAs(json("""{"as":"new"}""")))

        val entry = decodeFullEntry(json("""{"entry":{"kind":"tool","tool":{"state":"new","format":"new"}}}"""))
        assertEquals(ToolDetail("", "", ToolState.Ok, "", ToolFormat.Output, null), entry.tool)

        assertEquals(Unseen.Other, decodeFile(json("""{"path":"a","why":"new"}""")).unseen)
        assertEquals(ChangeKind.Update, decodeChanges(json("""{"files":[{"change":"new"}]}""")).files.single().change)

        val progress = decodeProgress(json("""{"plan":[{"state":"new"}],"agents":[{"state":"new"}],"tasks":[{"state":"new"}]}"""))
        assertEquals(StepState.Pending, progress.plan.single().state)
        assertEquals(TaskState.Done, progress.agents.single().state)
        assertEquals(TaskState.Unknown, progress.tasks.single().state)
        assertEquals(null, decodePulls(json("""{"pulls":[{"state":"new"}]}""")).pulls.single().state)
        assertEquals(Stop(StopReason.Other, "new"), decodeStop(json("""{"stop":{"why":"new"}}""")))
        assertEquals(Stop(StopReason.Other, ""), decodeStop(json("""{"stop":{}}""")))
        val detail = decodePullDetail(json("""{"checks":[{"state":"new"}],"opinions":[{"verdict":"new"}]}"""))
        assertEquals(CheckState.Running, detail.checks.single().state)
        assertEquals(null, detail.reviews.single().verdict)
        assertEquals(PullSummary(3, null), decodeSession(json("""{"pulls":{"count":3,"state":"new"}}""")).pulls)
        assertEquals(null, decodeSession(json("""{"pulls":{"count":0,"state":"open"}}""")).pulls)

        val sent = decodeTransferItem(json("""{"item":"1","from":{"kind":"new"},"state":"new","why":"no_space","size":-1}"""))
        assertEquals(TransferPlace.Device("", ""), sent.from)
        assertEquals(TransferContent.Unknown, sent.content)
        assertEquals(TransferState.Unknown to null, sent.state to sent.loss)
        assertEquals(TransferLoss.Other, decodeTransferItem(json("""{"state":"failed","why":"new"}""")).loss)

        val changed = """{"t":"event","event":"sessions","data":{"changed":[{"state":"new","cards":[
            {"id":"c1","kind":"new","text":"x","decisions":["allow"],"remember":"always"},
            {"id":"c2","kind":"files","files":[{"change":"new"}],"decisions":["new","deny"],"remember":"new"}]}]}}"""
        val decoded = (decodeMessage(json(changed)) as ComputerMessage.Sessions).changed.single()
        assertEquals(SessionState.Idle, decoded.state)
        assertEquals(Card("c1", emptyList(), null, CardContent.Computer("")), decoded.cards[0])
        val files = CardContent.Files("", listOf(FileChange("", ChangeKind.Update, "", null)))
        assertEquals(Card("c2", listOf(Decision.Deny), null, files), decoded.cards[1])
    }

    @Test
    fun omittedCapabilitiesAreDisabled() {
        val hello = decodeHello(json("""{"protocol":3,"sessions":[{"id":"s1"}]}"""))
        assertEquals(null, hello.images)
        assertEquals(null, hello.addresses)
        assertEquals(false, hello.present)
        assertEquals(null, hello.sessions[0].model)
        assertEquals(null, hello.sessions[0].project)
        assertEquals(emptySet<Ability>(), hello.sessions[0].abilities)
        assertEquals(false, hello.canSeeArchive)
        assertEquals(false, hello.canSeeFiles)
        assertEquals(false, hello.canSeeProgress)
        assertEquals(false, hello.canFinish)
        assertEquals(null, hello.transfer)
        assertEquals(null, hello.sessions[0].pulls)
        assertEquals(false, decodeStartOptions(json("{}")).canUseWorktree)
        val agents = decodeStartOptions(json("""{"agents":[{"id":"codex","missing":true,"help":"npm i -g codex"},{"id":"claude","missing":true},{"id":"x","help":1}]}""")).agents
        assertEquals(listOf("npm i -g codex", "", ""), agents.map { it.help })
    }

    @Test
    fun neverFails() {
        for (text in listOf("null", "1", "\"x\"", "[]", "{}", """{"t":1}""")) {
            assertEquals(text, ComputerMessage.Unknown, decodeMessage(json(text)))
        }
        decodeMessage(json("""{"t":"event","event":"sessions","data":{"changed":[null,{"cards":[3],"queue":{},"can":1}],"removed":[1]}}"""))
        decodeMessage(json("""{"t":"event","event":"entries","data":{"entries":[1,{"tool":2,"kind":"tool"}],"append":[null]}}"""))
        decodeArchive(json("""{"sessions":[null,{"record":1,"project":[],"can":[2,"new"]}],"more":1}"""))
        val decoders = listOf(
            ::decodePaired, ::decodeHello, ::decodeEntries, ::decodeEarlier, ::decodeFullEntry, ::decodeHave, ::decodeSentAs,
            ::decodeModeSet, ::decodeModelOptions, ::decodeStartOptions, ::decodeFolders, ::decodeStarted, ::decodeArchive, ::decodeQuotas,
            ::decodeChanges, ::decodeDiff, ::decodeFile, ::decodeProgress, ::decodePulls,
            ::decodeStop, ::decodePullReady, ::decodePullWords, ::decodeCreated, ::decodePullDetail, ::decodeHandOver, ::decodeReverted, ::decodeTreeCheck,
            ::decodeTransferPage, ::decodeTransferred,
        )
        for (data in listOf(null, JsonNull, json("[1]"), json("{}"), json("""{"same":true}"""))) decodeTaskOutput(data)
        decodeMessage(json("""{"t":"event","event":"progress","data":{"plan":[1],"agents":{},"tasks":[null,{"id":2,"exit":"x"}]}}"""))
        for (decode in decoders) for (data in listOf(null, JsonNull, json("[1]"), json("{}"))) decode(data)
    }

    @Test
    fun readsNumbersAlike() {
        fun have(number: String) = decodeHave(json("""{"have":$number}"""))
        assertEquals(1798012860000, have("1798012860000"))
        assertEquals(42, have("42.9"))
        assertEquals(1200, have("1.2e3"))
        assertEquals(0, have("1e300"))
        assertEquals(0, have("\"5\""))
        assertEquals(0, have("true"))
    }
}
