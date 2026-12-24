package io.github.bitdan.alula.protocol

import java.nio.ByteBuffer
import java.nio.charset.CharacterCodingException
import kotlinx.serialization.SerializationException
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.booleanOrNull

private const val MAX_DEPTH = 512
private const val MAX_WHOLE = 9_007_199_254_740_992.0
private val NUMBER = Regex("-?(0|[1-9][0-9]*)(\\.[0-9]+)?([eE][+-]?[0-9]+)?")

/** Throws [ProtocolError.NotJson] for anything but UTF-8 with JSON in it. */
internal fun parseJson(bytes: ByteArray): JsonElement {
    val value = try {
        // Unlike `decodeToString`, a fresh decoder reports broken UTF-8 instead of replacing it.
        Json.parseToJsonElement(Charsets.UTF_8.newDecoder().decode(ByteBuffer.wrap(bytes)).toString())
    } catch (_: CharacterCodingException) {
        throw ProtocolException(ProtocolError.NotJson)
    } catch (_: SerializationException) {
        throw ProtocolException(ProtocolError.NotJson)
    }
    if (!isStrict(value, 0)) throw ProtocolException(ProtocolError.NotJson)
    return value
}

/** The parser lets words without quotes through, which are not JSON. */
private fun isStrict(value: JsonElement, depth: Int): Boolean = when (value) {
    is JsonObject -> depth < MAX_DEPTH && value.values.all { isStrict(it, depth + 1) }
    is JsonArray -> depth < MAX_DEPTH && value.all { isStrict(it, depth + 1) }
    is JsonPrimitive -> value.isString || value.content in listOf("true", "false", "null") || NUMBER.matches(value.content)
}

// Reading without ever failing: what is missing or of another type becomes a plain default.

internal fun JsonElement?.fields(): Map<String, JsonElement> = this as? JsonObject ?: emptyMap()

internal fun JsonElement?.fieldsOrNull(): Map<String, JsonElement>? = this as? JsonObject

internal fun JsonElement?.list(): List<JsonElement> = this as? JsonArray ?: emptyList()

internal fun JsonElement?.text(): String = textOrNull() ?: ""

internal fun JsonElement?.textOrNull(): String? = (this as? JsonPrimitive)?.takeIf { it.isString }?.content

internal fun JsonElement?.flag(): Boolean = (this as? JsonPrimitive)?.takeIf { !it.isString }?.booleanOrNull == true

/** Null also beyond the 53 bits that every JSON implementation keeps exact. */
internal fun JsonElement?.numberOrNull(): Long? =
    (this as? JsonPrimitive)?.takeIf { !it.isString }?.content?.toDoubleOrNull()?.takeIf { it in -MAX_WHOLE..MAX_WHOLE }?.toLong()

internal fun JsonElement?.count(): Long = numberOrNull() ?: 0
