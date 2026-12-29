package io.github.bitdan.alula.ui

import kotlin.math.round

private val units = listOf("B", "KiB", "MiB", "GiB", "TiB")

internal fun transferSize(bytes: Long): String {
    if (bytes < 1024) return "$bytes B"
    var value = bytes.toDouble()
    var unit = 0
    while (value >= 1024 && unit < units.lastIndex) {
        value /= 1024
        unit++
    }
    return "${round(value * 10) / 10} ${units[unit]}"
}

// Completion requires acknowledgement even when all bytes have been sent.
internal fun transferPercent(have: Long, size: Long): Int =
    if (size <= 0) 0 else (have.toDouble() * 100 / size).toInt().coerceIn(0, 99)
