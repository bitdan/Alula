package io.github.bitdan.alula.sync

import io.github.bitdan.alula.connection.Cancellable
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.connection.ProbeOutcome
import io.github.bitdan.alula.connection.ProbeResult
import io.github.bitdan.alula.protocol.MAX_ADDRESSES
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** What was found out so far, by address. Null while it is being checked. */
public data class DiagnosisState(val results: Map<String, ProbeResult?> = emptyMap()) {
    val isChecking: Boolean get() = results.values.any { it == null }
}

/** All addresses in one sentence. */
public enum class Verdict {
    Checking,
    Connected,

    /** An address works, and this device is connecting with it. */
    Works,

    /** An address works, but the computer does not want this device or this version. The status says why. */
    TurnedDown,

    // None works.
    NoNetwork,
    Refused,
    Dropped,
    Stranger,
    Silent,
}

public enum class AddressProblem {
    /** Not an IP address with an optional port. */
    Invalid,

    /** As many as are kept. One has to go first. */
    TooMany,
}

/** Tries the addresses of one computer one by one, for as long as the user looks. Leaves its connection alone. */
public class Diagnosis(private val paired: PairedComputers, private val id: String) {
    private val mutableState = MutableStateFlow(DiagnosisState())
    private val running = mutableMapOf<String, Cancellable>()
    private var isStarted = false
    private var hasReconnected = false

    public val state: StateFlow<DiagnosisState> = mutableState.asStateFlow()

    /** From the beginning, also when it is still checking. */
    public fun start() {
        stop()
        isStarted = true
        mutableState.value = DiagnosisState()
        hasReconnected = false
        computer?.addresses?.forEach(::check)
    }

    /** Nothing is checked any more. What was found out stays. */
    public fun stop() {
        isStarted = false
        running.values.toList().forEach(Cancellable::cancel)
        running.clear()
        mutableState.value = DiagnosisState(state.value.results.filterValues { it != null })
    }

    /** To be called when the computer connected or its addresses changed: checks what is new, and what cannot be true any more. */
    public fun refresh() {
        if (!isStarted) return
        val computer = computer ?: return
        val inUse = computer.computer.state.value.address
        for (address in computer.addresses) {
            val result = state.value.results[address]
            val isOutdated = address == inUse && result != null && result.outcome != ProbeOutcome.Works
            if (isOutdated || address !in state.value.results) check(address)
        }
    }

    /** Saves what the user wrote and checks it at once. Null when that went well. */
    public fun add(text: String): AddressProblem? {
        val computer = computer ?: return null
        val known = computer.knownAddresses
        val address = readWrittenAddress(text, usualPort(known, computer.computer.state.value.address)) ?: return AddressProblem.Invalid
        if (known.size >= MAX_ADDRESSES && known.none { it.address == address }) return AddressProblem.TooMany
        paired.changeAddresses(id) { withWritten(it, address) }
        hasReconnected = false
        check(address)
        return null
    }

    /** The last one stays: without any the computer could never be found again. */
    public fun remove(address: String) {
        if ((computer?.addresses?.size ?: 0) <= 1) return
        paired.changeAddresses(id) { known -> known.filter { it.address != address } }
        running.remove(address)?.cancel()
        mutableState.value = DiagnosisState(state.value.results - address)
    }

    private val computer get() = paired.state.value.computers.find { it.id == id }

    private fun check(address: String) {
        running.remove(address)?.cancel()
        show(address, null)
        paired.probe(id, address) { result ->
            running.remove(address)
            show(address, result)
            if (result.outcome == ProbeOutcome.Works) reconnect()
        }?.let { running[address] = it }
    }

    private fun show(address: String, result: ProbeResult?) {
        mutableState.value = DiagnosisState(state.value.results + (address to result))
    }

    /** Once is enough: connecting tries every address. */
    private fun reconnect() {
        val computer = computer?.computer ?: return
        if (hasReconnected || computer.state.value.status !in WAITING) return
        hasReconnected = true
        computer.retryNow()
    }
}

/** Where only the way to the computer is missing. After the others it would be turned down again, or push out another device. */
private val WAITING =
    setOf(LinkStatus.Connecting, LinkStatus.Reconnecting, LinkStatus.NoNetwork, LinkStatus.Unreachable, LinkStatus.Quit, LinkStatus.Disabled)

/** The user's word counts for more than where the address came from before. */
internal fun withWritten(known: List<KnownAddress>, address: String): List<KnownAddress> =
    if (known.none { it.address == address }) known + KnownAddress(address, AddressSource.User)
    else known.map { if (it.address == address) it.copy(source = AddressSource.User) else it }

/** Of the address in use, or of the newest that the computer gave. */
public fun usualPort(known: List<KnownAddress>, inUse: String?): String {
    val address = inUse ?: (known.find { it.source == AddressSource.Computer } ?: known.firstOrNull())?.address
    return address.orEmpty().substringAfterLast(':')
}

/**
 * Of several failures the one that says most about the computer: whatever turned a connection down is closer
 * to it than silence.
 */
public fun judge(state: DiagnosisState, status: LinkStatus): Verdict {
    val outcomes = state.results.values.mapNotNull { it?.outcome }
    return when {
        status == LinkStatus.Online -> Verdict.Connected
        ProbeOutcome.Works in outcomes -> if (status in WAITING) Verdict.Works else Verdict.TurnedDown
        state.isChecking || outcomes.isEmpty() -> Verdict.Checking
        ProbeOutcome.NoNetwork in outcomes -> Verdict.NoNetwork
        ProbeOutcome.Refused in outcomes -> Verdict.Refused
        ProbeOutcome.Dropped in outcomes -> Verdict.Dropped
        ProbeOutcome.Stranger in outcomes -> Verdict.Stranger
        else -> Verdict.Silent
    }
}

/**
 * For the user to pass on, the same in every language. Says of the addresses only what kind they are, and
 * nothing about the computer, its keys or its sessions.
 */
public fun report(
    known: List<KnownAddress>,
    inUse: String?,
    status: LinkStatus,
    state: DiagnosisState,
    appVersion: String,
    system: String,
): String {
    val lines = known.mapIndexed { index, one ->
        val kind = (if (one.isTailscale) "Tailscale" else "LAN") + if (one.address.startsWith("[")) " IPv6" else " IPv4"
        val notes = listOfNotNull(
            "port ${one.address.substringAfterLast(':')}",
            "added by hand".takeIf { one.source == AddressSource.User },
            "worked before".takeIf { one.isProven },
            "in use".takeIf { one.address == inUse },
        )
        val result = state.results[one.address]
        val outcome = if (result == null) "not checked" else "${wire(result.outcome.name)}, ${result.took} ms"
        "${index + 1}. $kind (${notes.joinToString()}): $outcome"
    }
    return (listOf("Alula $appVersion, $system", "Connection: ${wire(status.name)}") + lines).joinToString("\n")
}

/** `NoNetwork` becomes `no_network`. */
private fun wire(name: String) = name.replace(Regex("(?<=[a-z])(?=[A-Z])"), "_").lowercase()
