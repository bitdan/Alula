@testable import AlulaProtocol

/// What protocol/examples/media.json means.
enum PictureExamples {
    private static let first = Picture(id: "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824", width: 1280, height: 720, bytes: 312_000)
    private static let second = Picture(id: "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", width: 3024, height: 4032, bytes: 1_843_200)

    private static func asked(_ at: Int64, _ text: String, _ images: [EntryImage], sent: String? = nil) -> ComputerMessage {
        let entry = Entry(id: "e\(at)", at: at, rev: 71 + at, kind: .user, text: text, sent: sent, images: images)
        return .entries(session: "s7", update: EntriesUpdate(gen: "g3", rev: 71 + at, reset: false, more: false, entries: [entry], append: []))
    }

    static let messages: [String: ComputerMessage] = [
        "带图片的提问": asked(50, "按这两张图改", [.here(first), .here(second)], sent: "req-message-send"),
        "只有图片，有的取不到了，有的还没准备好": asked(
            51, "", [.missing(.gone), .missing(.broken), .coming(width: 1080, height: 2400), .coming(width: nil, height: nil)]
        ),
        "条目里没有这张图": .response(id: "req-media-get-3", outcome: .failure(RemoteError(code: .notFound))),
    ]

    static func answers() -> [String: DecodingTests.Check] {
        [
            "接下来是缩略图的内容": DecodingTests.answer(.follows(bytes: 5), decodePictureAnswer),
            "图片已经清理": DecodingTests.answer(.missing(.gone), decodePictureAnswer),
        ]
    }

    static let requests: [String: RemoteOperation] = [
        "取缩略图": .mediaGet(session: "s7", gen: "g3", entry: "e50", image: first.id, size: .thumb),
        "取原图": .mediaGet(session: "s7", gen: "g3", entry: "e50", image: second.id, size: .full),
    ]
}
