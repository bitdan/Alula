package io.github.bitdan.alula.protocol

import kotlinx.serialization.json.JsonElement

public data class DesktopUpdate(
    val current: String, val target: String, val state: String, val progress: String, val notes: String,
)

public fun decodeDesktopUpdate(data: JsonElement?): DesktopUpdate {
    val root = data.fields()
    return DesktopUpdate(
        root["current"].text(), root["target"].text(), root["state"].text(),
        root["progress"].text(), root["notes"].text(),
    )
}
