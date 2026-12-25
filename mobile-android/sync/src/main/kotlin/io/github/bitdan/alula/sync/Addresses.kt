package io.github.bitdan.alula.sync

import io.github.bitdan.alula.protocol.MAX_ADDRESSES
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.flag
import io.github.bitdan.alula.protocol.isTailscale
import io.github.bitdan.alula.protocol.list
import io.github.bitdan.alula.protocol.text
import io.github.bitdan.alula.protocol.textOrNull
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonPrimitive

// Where a computer can be reached, and which addresses go when there are too many. The rules are in the
// protocol, under "地址的更新". The newest list comes first, so the oldest addresses are at the end.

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
) {
    val isTailscale: Boolean get() = isTailscale(address)
}

/**
 * The computer says where it is now, itself or with a pairing link. What it leaves out stays: it may not know
 * all of its addresses, such as one that a proxy app got from Tailscale.
 */
internal fun afterListing(known: List<KnownAddress>, reachedAt: String, listed: List<String>): List<KnownAddress> {
    val newest = listed.distinct().map { address -> known.find { it.address == address } ?: KnownAddress(address) }
    val merged = (newest + known.filter { it.address !in listed }).toMutableList()
    while (merged.size > MAX_ADDRESSES) {
        val removable = merged.asReversed().filter { it.address != reachedAt && it.source == AddressSource.Computer }
        // The oldest come first here. Only a Tailscale address may work from outside.
        val older = removable.filter { it.address !in listed }
        merged -= older.minWithOrNull(compareBy({ it.isTailscale }, { it.isProven })) ?: removable.firstOrNull() ?: break
    }
    return merged
}

/** A new connection. [listed] is null when the computer does not say where it is. */
internal fun afterGreeting(known: List<KnownAddress>, reachedAt: String, listed: List<String>?): List<KnownAddress> {
    val proven = known.map { if (it.address == reachedAt) it.copy(isProven = true) else it }
    return if (listed == null) proven else afterListing(proven, reachedAt, listed)
}

internal fun encodeAddresses(addresses: List<KnownAddress>): JsonElement = JsonArray(
    addresses.map {
        record(
            "address" to JsonPrimitive(it.address),
            "source" to JsonPrimitive(it.source.wire),
            "proven" to JsonPrimitive(it.isProven),
        )
    },
)

/** Earlier versions saved only the text of each. */
internal fun decodeKnownAddresses(value: JsonElement?): List<KnownAddress> = value.list().map { one ->
    one.textOrNull()?.let { return@map KnownAddress(it) }
    val saved = one.fields()
    val source = AddressSource.entries.find { it.wire == saved["source"].text() } ?: AddressSource.Computer
    KnownAddress(saved["address"].text(), source, saved["proven"].flag())
}
