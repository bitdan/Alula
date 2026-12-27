package io.github.bitdan.alula.protocol

/** What protocol/examples/media.json means. */
internal object PictureExamples {
    private val first = EntryImage.Here("2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824", 1280, 720, 312_000)
    private val second = EntryImage.Here("e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855", 3024, 4032, 1_843_200)

    private fun asked(at: Long, text: String, images: List<EntryImage>, sent: String? = null) = ComputerMessage.Entries(
        "s7",
        EntriesUpdate(
            "g3", 71 + at, reset = false, more = false,
            listOf(Entry("e$at", at, 71 + at, EntryKind.User, text, null, sent, null, null, null, images = images)), emptyList(),
        ),
    )

    val messages: Map<String, ComputerMessage> = mapOf(
        "带图片的提问" to asked(50, "按这两张图改", listOf(first, second), sent = "req-message-send"),
        "只有图片，有的取不到了，有的还没准备好" to asked(
            51, "",
            listOf(
                EntryImage.Missing(PictureLoss.Gone), EntryImage.Missing(PictureLoss.Broken),
                EntryImage.Coming(1080, 2400), EntryImage.Coming(null, null),
            ),
        ),
        "条目里没有这张图" to FinishExamples.failed("req-media-get-3", ErrorCode.NotFound),
    )

    val answers: Map<String, Answer<*>> = mapOf(
        "接下来是缩略图的内容" to Answer(PictureAnswer.Follows(5), ::decodePictureAnswer),
        "图片已经清理" to Answer(PictureAnswer.Missing(PictureLoss.Gone), ::decodePictureAnswer),
    )

    val requests: Map<String, RemoteOperation> = mapOf(
        "取缩略图" to RemoteOperation.MediaGet("s7", "g3", "e50", first.id, PictureSize.Thumb),
        "取原图" to RemoteOperation.MediaGet("s7", "g3", "e50", second.id, PictureSize.Full),
    )
}
