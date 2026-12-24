package io.github.bitdan.alula.markdown

import java.io.File
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import org.junit.Assert.assertEquals
import org.junit.Assert.assertSame
import org.junit.Assert.assertTrue
import org.junit.Test

class MarkdownTest {
    private val cases = Json.parseToJsonElement(File(System.getProperty("alula.behavior"), "markdown.json").readText()).jsonArray.map { it.jsonObject }
    private val texts = cases.map { it.getValue("text").jsonPrimitive.content }

    @Test
    fun readsEveryCase() {
        for (case in cases) {
            val name = case.getValue("name").jsonPrimitive.content
            val blocks = parseMarkdown(case.getValue("text").jsonPrimitive.content)
            assertEquals(name, case["blocks"], describe(blocks))
            case["plain"]?.let { assertEquals(name, it.jsonPrimitive.content, plainText(blocks)) }
        }
    }

    @Test
    fun streamsWithoutTouchingFinishedParts() {
        for (separator in listOf("\n\n", "\n\n\n# 标题\n\n")) {
            val text = texts.filterNot { "没写完" in it || '\r' in it }.joinToString(separator) + "\n"
            val streaming = StreamingMarkdown()
            var previous = emptyList<Part>()
            for (end in 0..text.length) {
                val parts = streaming.update(text.take(end))
                previous.dropLast(1).forEachIndexed { index, part -> assertSame(part, parts[index]) }
                assertEquals(parts.indices.toList(), parts.map { it.index })
                previous = parts
            }
            assertTrue(previous.size > 20)
            assertEquals(describe(parseMarkdown(text)), describe(previous.flatMap { it.blocks }))
        }
    }

    @Test
    fun keepsListsAndCodeWhole() {
        fun closed(text: String) = StreamingMarkdown().update(text).size - 1
        assertEquals(0, closed("```\na\n\nbbbbb\n"))
        assertEquals(0, closed("- a\n\n- bbbbbbbbbbbbb"))
        assertEquals(0, closed("para\n\n1"))
        assertEquals(1, closed("para\n\nnext"))
        assertEquals(1, closed("para\n\n2024 was a year"))
    }

    @Test
    fun startsOverWhenTheTextWasReplaced() {
        val streaming = StreamingMarkdown()
        streaming.update("one\n\ntwo\n\nthree")
        assertEquals("else", plainText(streaming.update("else").single().blocks))
    }

    /** Each of these takes minutes when anything is looked for again and again. */
    @Test(timeout = 20_000)
    fun isQuickWithStrangeInput() {
        for (mark in listOf("*", "**a ", "_a", "[", "[a](", "`", "`a``", "<", "> ", "- ", "|", "~~a", "&", "http://", "1. ", "\\", "(", "a\n\n- ")) {
            parseMarkdown(mark.repeat(64 * 1024 / mark.length))
        }
        parseMarkdown((1..300).joinToString("a") { "`".repeat(it) })
    }

    private fun describe(blocks: List<Block>): JsonElement = JsonArray(blocks.map(::describe))

    private fun describe(block: Block): JsonElement = when (block) {
        is Block.Paragraph -> describeText(block.text)
        is Block.Heading -> JsonObject(mapOf("heading" to JsonPrimitive(block.level), "text" to describeText(block.text)))
        is Block.Code -> JsonObject(mapOf("code" to JsonPrimitive(block.text), "language" to JsonPrimitive(block.language)))
        is Block.Quote -> JsonObject(mapOf("quote" to describe(block.blocks)))
        is Block.Items -> JsonObject(
            buildMap {
                put("items", JsonArray(block.items.map { describe(it.blocks) }))
                block.start?.let { put("start", JsonPrimitive(it)) }
                if (block.items.any { it.isDone != null }) put("done", JsonArray(block.items.map { JsonPrimitive(it.isDone) }))
            },
        )
        is Block.Table -> JsonObject(mapOf("table" to JsonArray(block.rows.map { row -> JsonArray(row.map(::describeText)) })))
        Block.Rule -> JsonPrimitive("rule")
    }

    private fun describeText(spans: List<Span>): JsonElement = JsonArray(
        spans.map { span ->
            val styles = listOfNotNull(
                "bold".takeIf { span.isBold },
                "italic".takeIf { span.isItalic },
                "struck".takeIf { span.isStruck },
                "code".takeIf { span.isCode },
                span.link?.let { "link=$it" },
            )
            if (styles.isEmpty()) JsonPrimitive(span.text) else JsonObject(mapOf(span.text to JsonPrimitive(styles.joinToString(" "))))
        },
    )
}
