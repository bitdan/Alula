@testable import AlulaProtocol

/// What protocol/examples/transfer.json means.
enum TransferExamples {
    private static let hello = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
    private static let tablet = TransferPlace.device(id: "pQ3xY8", name: "客厅的平板")
    private static let small = TransferContent.file(name: "a.txt", size: 5, sha256: hello)
    private static let quote = TransferItem(
        id: "5c1e", from: .computer, to: .me, at: 1_798_362_060_000,
        content: .file(name: "报价.pdf", size: 1_048_576, sha256: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
        state: .waiting, until: 1_798_966_860_000, seq: 2
    )
    private static let room = TransferItem(
        id: "3f9a", from: .me, to: .computer, at: 1_798_362_000_000, content: .text("会议室改到 302"), state: .done, seq: 1
    )

    private static func photo(_ state: TransferState, loss: TransferLoss? = nil, have: Int64 = 0, until: Int64? = nil) -> TransferItem {
        TransferItem(
            id: "8b22", from: .me, to: .computer, at: 1_798_362_120_000, content: .file(name: "IMG_2041.jpg", size: 5, sha256: hello),
            state: state, loss: loss, have: have, until: until, seq: 3
        )
    }

    private static func later(
        _ id: String, _ seq: Int64, from: TransferPlace = .computer, to: TransferPlace = .me, _ content: TransferContent, _ state: TransferState = .waiting,
        loss: TransferLoss? = nil, have: Int64 = 0, until: Int64? = nil
    ) -> TransferItem {
        TransferItem(id: id, from: from, to: to, at: 1_798_362_180_000, content: content, state: state, loss: loss, have: have, until: until, seq: seq)
    }

    private static func failed(_ id: String, _ code: ErrorCode) -> ComputerMessage {
        .response(id: id, outcome: .failure(RemoteError(code: code)))
    }

    static let messages: [String: ComputerMessage] = [
        "电脑还不能转交": failed("req-transfer-text-2", .notPossible),
        "已经结束，不用再发": failed("req-transfer-put", .alreadyHandled),
        "互传有变化": .transfers([
            later("9e40", 4, .text("https://example.com/a?b=1"), until: 1_798_966_980_000),
            photo(.moving, have: 3, until: 1_798_966_980_000),
        ]),
        "不再等了，和各种没传成": .transfers([
            later("a1", 5, .text("旧的"), .expired),
            later("a2", 6, small, .failed, loss: .changed),
            later("a3", 7, from: .me, to: .computer, small, .failed, loss: .mismatch, have: 5),
        ]),
        "另一台设备发来的": .transfers([later("b7", 8, from: tablet, .text("收到"), until: 1_798_966_980_000)]),
    ]

    static func answers() -> [String: DecodingTests.Check] {
        [
            "收发记录": DecodingTests.answer(TransferPage(items: [quote, room], more: true), decodeTransferPage),
            "电脑收下了文字": DecodingTests.answer(room, decodeTransferred),
            "电脑愿意收": DecodingTests.answer(photo(.waiting, until: 1_798_966_920_000), decodeTransferred),
            "电脑放不下": DecodingTests.answer(photo(.failed, loss: .noSpace), decodeTransferred),
            "从第几个字节接着发": DecodingTests.answer(2, decodeHave),
            "接下来就是内容": DecodingTests.answer(524_288, decodeHave),
            "取消了": DecodingTests.answer(photo(.cancelled, have: 2), decodeTransferred),
        ]
    }

    static let requests: [String: RemoteOperation] = [
        "会互传的 App 打招呼": .hello(protocol: 3, app: "0.2.0", address: "100.101.2.3:27866", transfer: true),
        "看收发记录": .transferList(),
        "往前翻和电脑之间的记录": .transferList(peer: .computer, before: "3f9a"),
        "给电脑发文字": .transferText(item: "3f9a", to: .computer, text: "会议室改到 302"),
        "引用原消息": .transferText(item: "3f9b", to: .computer, text: "会议室改到 302", replyTo: "3f9a"),
        "给另一台设备发文字": .transferText(item: "77d0", to: tablet, text: "在吗"),
        "给电脑发文件": .transferOffer(item: "8b22", to: .computer, name: "IMG_2041.jpg", size: 5, sha256: hello),
        "按文件发送": .transferOffer(item: "8b23", to: .computer, name: "IMG_2041.jpg", size: 5, sha256: hello, asFile: true),
        "开始发文件的内容": .transferPut(item: "8b22"),
        "接着收文件的内容": .transferGet(item: "5c1e", at: 524_288),
        "收好了": .transferFinish(item: "5c1e"),
        "没收成": .transferFinish(item: "5c1e", why: .noSpace),
        "取消": .transferCancel(item: "8b22"),
    ]
}
