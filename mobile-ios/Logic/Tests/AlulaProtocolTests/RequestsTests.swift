import Foundation
import Testing

@testable import AlulaProtocol

/// Every example from the app, written by this app.
struct RequestsTests {
    private let requests: [String: RemoteOperation] = [
        "配对": .pair(secret: "AAECAwQFBgcICQoLDA0ODw", name: "我的平板", platform: .ios),
        "打招呼": .hello(protocol: 3, app: "0.1.0", address: "100.101.2.3:27866"),
        "保持连接": .ping(),
        "在后台保持连接": .ping(background: true),
        "第一次打开会话": .sessionOpen(session: "s7"),
        "带着缓存打开": .sessionOpen(session: "s7", known: KnownEntries(gen: "g3", rev: 108)),
        "打开会话，也要进度": .sessionOpen(session: "s7", known: KnownEntries(gen: "g3", rev: 108), progress: true),
        "往前翻": .sessionBefore(session: "s7", gen: "g3", before: "e40"),
        "取全文": .entryGet(session: "s7", gen: "g3", entry: "e39"),
        "关上会话": .sessionClose(session: "s7"),
        "发消息，忙时排队": .messageSend(session: "s7", text: "再跑一遍测试", delivery: .queue),
        "追加到这一轮": .messageSend(session: "s7", text: "先别改配置", delivery: .now),
        "传一张图片的第一块": .imagePut(image: "img-1", size: 9, at: 0, data: [0xff, 0xd8, 0xff, 0xe0, 0x00, 0x10]),
        "带图片的消息": .messageSend(session: "s7", text: "这里为什么报错？", delivery: .queue, images: ["img-1"]),
        "停止": .turnStop(session: "s7"),
        "放行停着的队列里的下一条": .queueNext(session: "s7"),
        "切换权限模式": .modeSet(session: "s7", mode: "bypassPermissions"),
        "能换成哪些模型": .sessionOptions(session: "s7"),
        "换模型": .modelSet(session: "s7", model: "opus", effort: "medium"),
        "只换思考强度": .modelSet(session: "s7", effort: "high"),
        "新建时能选什么": .startOptions,
        "电脑上有哪些文件夹": .folderList(),
        "一个文件夹里的": .folderList(path: #"F:\project"#),
        "新建对话": .sessionStart(
            project: #"F:\project\Winc"#, agent: "claude", text: "给导出功能补测试", model: "opus", effort: "high", mode: "default"
        ),
        "新建对话，都用平时的": .sessionStart(project: #"F:\project\Winc"#, agent: "codex", text: "看看这个项目"),
        "在新工作树里新建": .sessionStart(project: #"F:\project\Winc"#, agent: "claude", text: "修登录超时", worktree: true),
        "新建时带图片": .sessionStart(project: #"F:\project\Winc"#, agent: "claude", text: "照这张图改", images: ["img-1", "img-2"]),
        "带着历史换到另一家": .sessionCarry(session: "s7", agent: "codex"),
        "从一轮的末尾分叉": .sessionFork(session: "s7", gen: "g3", entry: "e43"),
        "分叉整段会话": .sessionFork(session: "s7"),
        "收藏": .sessionPin(session: "s7", pinned: true),
        "标为未读": .sessionUnread(session: "s7", unread: true),
        "改名": .sessionRename(session: "s7", name: "登录重试"),
        "归档": .sessionArchive(session: "s7", warned: false),
        "提醒过，还是要归档": .sessionArchive(session: "s7", warned: true),
        "从列表移除": .sessionDelete(session: "s7", forever: false, warned: false),
        "永久删除": .sessionDelete(session: "s7", forever: true, warned: true),
        "有哪些已归档的": .archiveList,
        "预览已归档的会话": .archivePreview(record: "codex:77e0"),
        "剩下多少额度": .quotaGet,
        "取消归档": .archiveRestore(record: "codex:77e0"),
        "删除已归档的": .archiveDelete(record: "codex:77e0", forever: true),
        "改了哪些文件": .changesList(session: "s7"),
        "一个文件的差异": .changesDiff(session: "s7", path: "src/login.rs"),
        "看一个文件": .fileRead(session: "s7", path: "src/login.rs"),
        "后台任务的输出": .taskOutputGet(session: "s7", task: "3"),
        "再问一次输出": .taskOutputGet(session: "s7", task: "3", mark: "9f2c61d0"),
        "停止一个后台任务": .taskStop(session: "s7", task: "3"),
        "开过的 PR": .pullList(session: "s7"),
        "看过了": .sessionSeen(session: "s7"),
        "静音": .sessionMute(session: "s7", muted: true),
        "允许": .answerCard(session: "s7", card: "c12", answer: .decide(.allow)),
        "允许并记住": .answerCard(session: "s7", card: "c12", answer: .decide(.allowRemember)),
        "拒绝": .answerCard(session: "s7", card: "c12", answer: .decide(.deny)),
        "取消整轮": .answerCard(session: "s7", card: "c14", answer: .decide(.cancel)),
        "退回计划并写意见": .answerCard(session: "s7", card: "c17", answer: .decide(.deny, feedback: "先别动数据库")),
        "回答提问": .answerCard(session: "s7", card: "c18", answer: .answer([QuestionAnswer(options: [0], text: "")])),
        "自己写答案": .answerCard(session: "s7", card: "c18", answer: .answer([QuestionAnswer(options: [], text: "只改后端")])),
        "跳过提问": .answerCard(session: "s7", card: "c18", answer: .skip),
        "下载桌面更新": .desktopUpdate(action: "prepare", target: "0.4.1"),
    ]

    @Test func writesEveryExample() throws {
        // This one stands for a request that no version knows yet.
        let examples = try Examples.messages().filter { $0.from == "app" && $0.name != "新版本才有的请求" }
        let requests = requests.merging(FinishExamples.requests) { one, _ in one }.merging(IssueExamples.requests) { one, _ in one }
            .merging(ScheduleExamples.requests) { one, _ in one }
            .merging(TransferExamples.requests) { one, _ in one }
            .merging(PictureExamples.requests) { one, _ in one }
        #expect(examples.map(\.name).sorted() == requests.keys.sorted(), "Examples without a test, or the other way round")
        for example in examples {
            guard let operation = requests[example.name] else { continue }
            let written = encodeRequest(id: JSONValue?(example.message).fields["id"].text, operation)
            #expect(try parseJson(written) == example.message, "\(example.name)")
        }
    }

    @Test func writesWholeNumbersAsSuch() {
        let known = KnownEntries(gen: "g", rev: 1_798_012_860_000)
        let written = String(decoding: encodeRequest(id: "1", .sessionOpen(session: "a/b", known: known)), as: UTF8.self)
        #expect(written.contains(/"rev":1798012860000[,}]/), "\(written)")
        #expect(written.contains(#""a/b""#), "\(written)")
    }
}
