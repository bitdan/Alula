package io.github.bitdan.alula.protocol

/** What protocol/examples/transfer.json means. */
internal object TransferExamples {
    private const val HELLO = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824"
    private val tablet = TransferPlace.Device("pQ3xY8", "客厅的平板")

    private val quote = TransferItem(
        "5c1e", TransferPlace.Computer, TransferPlace.Me, 1_798_362_060_000,
        TransferContent.File("报价.pdf", 1_048_576, "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"),
        TransferState.Waiting, until = 1_798_966_860_000, seq = 2,
    )
    private val room = TransferItem(
        "3f9a", TransferPlace.Me, TransferPlace.Computer, 1_798_362_000_000, TransferContent.Text("会议室改到 302"), TransferState.Done, seq = 1,
    )
    private val photo = TransferItem(
        "8b22", TransferPlace.Me, TransferPlace.Computer, 1_798_362_120_000,
        TransferContent.File("IMG_2041.jpg", 5, HELLO), TransferState.Waiting, until = 1_798_966_920_000, seq = 3,
    )
    private val later = quote.copy(at = 1_798_362_180_000, until = null)
    private val small = TransferContent.File("a.txt", 5, HELLO)

    val messages: Map<String, ComputerMessage> = mapOf(
        "电脑还不能转交" to FinishExamples.failed("req-transfer-text-2", ErrorCode.NotPossible),
        "已经结束，不用再发" to FinishExamples.failed("req-transfer-put", ErrorCode.AlreadyHandled),
        "互传有变化" to ComputerMessage.Transfers(
            listOf(
                later.copy(id = "9e40", seq = 4, content = TransferContent.Text("https://example.com/a?b=1"), until = 1_798_966_980_000),
                photo.copy(state = TransferState.Moving, have = 3, until = 1_798_966_980_000),
            ),
        ),
        "不再等了，和各种没传成" to ComputerMessage.Transfers(
            listOf(
                later.copy(id = "a1", seq = 5, content = TransferContent.Text("旧的"), state = TransferState.Expired),
                later.copy(id = "a2", seq = 6, content = small, state = TransferState.Failed, loss = TransferLoss.Changed),
                TransferItem(
                    "a3", TransferPlace.Me, TransferPlace.Computer, later.at, small, TransferState.Failed, TransferLoss.Mismatch, have = 5, seq = 7,
                ),
            ),
        ),
        "另一台设备发来的" to ComputerMessage.Transfers(
            listOf(later.copy(id = "b7", seq = 8, from = tablet, content = TransferContent.Text("收到"), until = 1_798_966_980_000)),
        ),
    )

    val answers: Map<String, Answer<*>> = mapOf(
        "收发记录" to Answer(TransferPage(listOf(quote, room), more = true), ::decodeTransferPage),
        "电脑收下了文字" to Answer(room, ::decodeTransferred),
        "电脑愿意收" to Answer(photo, ::decodeTransferred),
        "电脑放不下" to Answer(photo.copy(state = TransferState.Failed, loss = TransferLoss.NoSpace, until = null), ::decodeTransferred),
        "从第几个字节接着发" to Answer(2L, ::decodeHave),
        "接下来就是内容" to Answer(524_288L, ::decodeHave),
        "取消了" to Answer(photo.copy(state = TransferState.Cancelled, have = 2, until = null), ::decodeTransferred),
    )

    val requests: Map<String, RemoteOperation> = mapOf(
        "会互传的 App 打招呼" to RemoteOperation.Hello(3, "0.2.0", "100.101.2.3:27866", transfer = true),
        "看收发记录" to RemoteOperation.TransferList(),
        "往前翻和电脑之间的记录" to RemoteOperation.TransferList(TransferPlace.Computer, "3f9a"),
        "给电脑发文字" to RemoteOperation.TransferText("3f9a", TransferPlace.Computer, "会议室改到 302"),
        "引用原消息" to RemoteOperation.TransferText("3f9b", TransferPlace.Computer, "会议室改到 302", "3f9a"),
        "给另一台设备发文字" to RemoteOperation.TransferText("77d0", tablet, "在吗"),
        "给电脑发文件" to RemoteOperation.TransferOffer("8b22", TransferPlace.Computer, "IMG_2041.jpg", 5, HELLO),
        "按文件发送" to RemoteOperation.TransferOffer("8b23", TransferPlace.Computer, "IMG_2041.jpg", 5, HELLO, asFile = true),
        "开始发文件的内容" to RemoteOperation.TransferPut("8b22"),
        "接着收文件的内容" to RemoteOperation.TransferGet("5c1e", 524_288),
        "收好了" to RemoteOperation.TransferFinish("5c1e"),
        "没收成" to RemoteOperation.TransferFinish("5c1e", TransferLoss.NoSpace),
        "取消" to RemoteOperation.TransferCancel("8b22"),
    )
}
