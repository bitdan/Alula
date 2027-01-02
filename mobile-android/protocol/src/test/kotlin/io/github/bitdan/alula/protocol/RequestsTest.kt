package io.github.bitdan.alula.protocol

import java.util.Base64
import org.junit.Assert.assertEquals
import org.junit.Test

/** Every example from the app, written by this app. */
class RequestsTest {
    private val requests: Map<String, RemoteOperation> = mapOf(
        "配对" to RemoteOperation.Pair("AAECAwQFBgcICQoLDA0ODw", "我的平板", Platform.Ios),
        "打招呼" to RemoteOperation.Hello(3, "0.1.0", "100.101.2.3:27866"),
        "保持连接" to RemoteOperation.Ping(),
        "在后台保持连接" to RemoteOperation.Ping(background = true),
        "第一次打开会话" to RemoteOperation.SessionOpen("s7"),
        "带着缓存打开" to RemoteOperation.SessionOpen("s7", KnownEntries("g3", 108)),
        "打开会话，也要进度" to RemoteOperation.SessionOpen("s7", KnownEntries("g3", 108), progress = true),
        "往前翻" to RemoteOperation.SessionBefore("s7", "g3", "e40"),
        "取全文" to RemoteOperation.EntryGet("s7", "g3", "e39"),
        "关上会话" to RemoteOperation.SessionClose("s7"),
        "发消息，忙时排队" to RemoteOperation.MessageSend("s7", "再跑一遍测试", Delivery.Queue),
        "追加到这一轮" to RemoteOperation.MessageSend("s7", "先别改配置", Delivery.Now),
        "传一张图片的第一块" to RemoteOperation.ImagePut("img-1", 9, 0, Base64.getDecoder().decode("/9j/4AAQ")),
        "带图片的消息" to RemoteOperation.MessageSend("s7", "这里为什么报错？", Delivery.Queue, listOf("img-1")),
        "停止" to RemoteOperation.TurnStop("s7"),
        "放行停着的队列里的下一条" to RemoteOperation.QueueNext("s7"),
        "切换权限模式" to RemoteOperation.ModeSet("s7", "bypassPermissions"),
        "能换成哪些模型" to RemoteOperation.SessionOptions("s7"),
        "换模型" to RemoteOperation.ModelSet("s7", model = "opus", effort = "medium"),
        "只换思考强度" to RemoteOperation.ModelSet("s7", effort = "high"),
        "新建时能选什么" to RemoteOperation.StartOptions,
        "电脑上有哪些文件夹" to RemoteOperation.FolderList(),
        "一个文件夹里的" to RemoteOperation.FolderList("F:\\project"),
        "新建对话" to
            RemoteOperation.SessionStart("F:\\project\\Winc", "claude", "给导出功能补测试", model = "opus", effort = "high", mode = "default"),
        "新建对话，都用平时的" to RemoteOperation.SessionStart("F:\\project\\Winc", "codex", "看看这个项目"),
        "在新工作树里新建" to RemoteOperation.SessionStart("F:\\project\\Winc", "claude", "修登录超时", worktree = true),
        "新建时带图片" to RemoteOperation.SessionStart("F:\\project\\Winc", "claude", "照这张图改", images = listOf("img-1", "img-2")),
        "带着历史换到另一家" to RemoteOperation.SessionCarry("s7", "codex"),
        "从一轮的末尾分叉" to RemoteOperation.SessionFork("s7", "g3", "e43"),
        "分叉整段会话" to RemoteOperation.SessionFork("s7"),
        "收藏" to RemoteOperation.SessionPin("s7", true),
        "标为未读" to RemoteOperation.SessionUnread("s7", true),
        "改名" to RemoteOperation.SessionRename("s7", "登录重试"),
        "归档" to RemoteOperation.SessionArchive("s7", warned = false),
        "提醒过，还是要归档" to RemoteOperation.SessionArchive("s7", warned = true),
        "从列表移除" to RemoteOperation.SessionDelete("s7", forever = false, warned = false),
        "永久删除" to RemoteOperation.SessionDelete("s7", forever = true, warned = true),
        "有哪些已归档的" to RemoteOperation.ArchiveList,
        "预览已归档的会话" to RemoteOperation.ArchivePreview("codex:77e0"),
        "剩下多少额度" to RemoteOperation.QuotaGet,
        "取消归档" to RemoteOperation.ArchiveRestore("codex:77e0"),
        "删除已归档的" to RemoteOperation.ArchiveDelete("codex:77e0", forever = true),
        "改了哪些文件" to RemoteOperation.ChangesList("s7"),
        "一个文件的差异" to RemoteOperation.ChangesDiff("s7", "src/login.rs"),
        "看一个文件" to RemoteOperation.FileRead("s7", "src/login.rs"),
        "后台任务的输出" to RemoteOperation.TaskOutputGet("s7", "3"),
        "再问一次输出" to RemoteOperation.TaskOutputGet("s7", "3", "9f2c61d0"),
        "停止一个后台任务" to RemoteOperation.TaskStop("s7", "3"),
        "开过的 PR" to RemoteOperation.PullList("s7"),
        "看过了" to RemoteOperation.SessionSeen("s7"),
        "静音" to RemoteOperation.SessionMute("s7", true),
        "允许" to answer("c12", CardAnswer.Decide(Decision.Allow)),
        "允许并记住" to answer("c12", CardAnswer.Decide(Decision.AllowRemember)),
        "拒绝" to answer("c12", CardAnswer.Decide(Decision.Deny)),
        "取消整轮" to answer("c14", CardAnswer.Decide(Decision.Cancel)),
        "退回计划并写意见" to answer("c17", CardAnswer.Decide(Decision.Deny, "先别动数据库")),
        "回答提问" to answer("c18", CardAnswer.Answer(listOf(QuestionAnswer(listOf(0), "")))),
        "自己写答案" to answer("c18", CardAnswer.Answer(listOf(QuestionAnswer(emptyList(), "只改后端")))),
        "跳过提问" to answer("c18", CardAnswer.Skip),
        "下载桌面更新" to RemoteOperation.DesktopUpdate("prepare", "0.4.1"),
    ) + FinishExamples.requests + IssueExamples.requests + ScheduleExamples.requests + TransferExamples.requests + PictureExamples.requests

    private fun answer(card: String, answer: CardAnswer) = RemoteOperation.AnswerCard("s7", card, answer)

    @Test
    fun writesEveryExample() {
        // This one stands for a request that no version knows yet.
        val examples = Examples.messages.filter { it.from == "app" && it.name != "新版本才有的请求" }
        assertEquals("Examples without a test, or the other way round", examples.map { it.name }.sorted(), requests.keys.sorted())
        for (example in examples) {
            val written = encodeRequest(example.message["id"].text(), requests.getValue(example.name))
            assertEquals(example.name, example.message, parseJson(written))
        }
    }

    @Test
    fun writesWholeNumbersAsSuch() {
        val written = String(encodeRequest("1", RemoteOperation.SessionOpen("a/b", KnownEntries("g", 1798012860000))))
        assert("\"rev\":1798012860000}" in written || "\"rev\":1798012860000," in written) { written }
        assert("\"a/b\"" in written) { written }
    }
}
