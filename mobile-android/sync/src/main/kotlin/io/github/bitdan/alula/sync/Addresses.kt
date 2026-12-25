package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.MAX_ADDRESSES
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.flag
import io.github.bitdan.alula.protocol.list
import io.github.bitdan.alula.protocol.text
import io.github.bitdan.alula.protocol.textOrNull
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive

// Where a computer can be reached, and when an address is given up. The rules are in the protocol, under
// "地址的更新". The newest list comes first, so the oldest addresses are at the end.

public enum class AddressSource(internal val wire: String) {
    /** From a pairing link, or from the computer itself. */
    Computer("computer"),

    /** Written by the user, so only the user takes it away. Nothing makes these yet. */
    User("user"),
}

public data class KnownAddress(
    val address: String,
    val source: AddressSource = AddressSource.Computer,
    /** It has led to the computer at least once. */
    val isProven: Boolean = false,
    /** The computer has stopped listing it. That may be for a moment only. */
    val isMissing: Boolean = false,
)

/** A pairing link of a known computer was used. It says nothing about the addresses it leaves out. */
internal fun afterPairing(known: List<KnownAddress>, reachedAt: String, scanned: List<String>): List<KnownAddress> =
    merge(known, reachedAt, scanned)

/** The computer says where it is now, in the middle of a connection. Nothing is given up for that alone. */
internal fun afterListing(known: List<KnownAddress>, reachedAt: String, listed: List<String>): List<KnownAddress> =
    merge(known.map { it.copy(isMissing = it.address !in listed) }, reachedAt, listed)

/** A new connection. [listed] is null when the computer does not say where it is. */
internal fun afterGreeting(known: List<KnownAddress>, reachedAt: String, listed: List<String>?): List<KnownAddress> {
    val proven = known.map { if (it.address == reachedAt) it.copy(isProven = true) else it }
    if (listed == null) return proven
    // Missing before this connection and still missing, while one that is listed works.
    val isGivenUp = { one: KnownAddress ->
        reachedAt in listed && one.isMissing && one.address !in listed && one.source == AddressSource.Computer
    }
    return afterListing(proven.filterNot(isGivenUp), reachedAt, listed)
}

private fun merge(known: List<KnownAddress>, reachedAt: String, newest: List<String>): List<KnownAddress> {
    val fresh = newest.distinct().map { address -> (known.find { it.address == address } ?: KnownAddress(address)).copy(isMissing = false) }
    val merged = (fresh + known.filter { it.address !in newest }).toMutableList()
    while (merged.size > MAX_ADDRESSES) {
        val removable = merged.filter { it.address != reachedAt && it.source == AddressSource.Computer }
        val older = removable.filter { it.address !in newest }
        merged -= older.lastOrNull { !it.isProven } ?: older.lastOrNull() ?: removable.lastOrNull() ?: break
    }
    return merged
}

internal fun encodeAddresses(addresses: List<KnownAddress>): JsonElement = JsonArray(
    addresses.map {
        record(
            "address" to JsonPrimitive(it.address),
            "source" to JsonPrimitive(it.source.wire),
            "proven" to JsonPrimitive(it.isProven),
            "missing" to JsonPrimitive(it.isMissing),
        )
    },
)

/** Earlier versions saved only the text of each. */
internal fun decodeKnownAddresses(value: JsonElement?): List<KnownAddress> = value.list().map { one ->
    one.textOrNull()?.let { return@map KnownAddress(it) }
    val saved = one.fields()
    val source = AddressSource.entries.find { it.wire == saved["source"].text() } ?: AddressSource.Computer
    KnownAddress(saved["address"].text(), source, saved["proven"].flag(), saved["missing"].flag())
}
