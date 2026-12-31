package io.github.bitdan.alula.protocol

import java.io.File
import java.security.SecureRandom
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import org.junit.Assert.assertThrows

class Example(val name: String, val from: String, val message: JsonObject)

/** The files in crates/alula-remote/protocol/examples, which the computer is tested against too. */
object Examples {
    val messages: List<Example> = listOf("connect", "conversation", "actions", "cards", "finish", "issues", "schedules", "transfer", "media", "desktop-update").flatMap { file ->
        read(file).list().map { Example(it.fields()["name"].text(), it.fields()["from"].text(), it.fields()["message"] as JsonObject) }
    }

    fun read(file: String): JsonElement = Json.parseToJsonElement(File(System.getProperty("alula.examples"), "$file.json").readText())
}

fun json(text: String): JsonElement = parseJson(text.toByteArray())

fun hex(text: String): ByteArray = text.chunked(2).map { it.toInt(16).toByte() }.toByteArray()

fun toHex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }

fun randomKeyPair(): KeyPair = KeyPair.from(ByteArray(KEY_LENGTH).also { SecureRandom().nextBytes(it) })

fun assertFails(error: ProtocolError, run: () -> Unit) {
    org.junit.Assert.assertEquals(error, assertThrows(ProtocolException::class.java) { run() }.error)
}
