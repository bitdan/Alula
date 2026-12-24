package io.github.bitdan.alula.sync

import io.github.bitdan.alula.connection.Cancellable
import io.github.bitdan.alula.connection.ConnectionTools
import io.github.bitdan.alula.connection.LinkOptions
import io.github.bitdan.alula.connection.PairResult
import io.github.bitdan.alula.connection.pairWith
import io.github.bitdan.alula.protocol.KeyPair
import io.github.bitdan.alula.protocol.PairingLink
import io.github.bitdan.alula.protocol.Platform
import io.github.bitdan.alula.protocol.fields
import io.github.bitdan.alula.protocol.fromBase64Url
import io.github.bitdan.alula.protocol.list
import io.github.bitdan.alula.protocol.text
import io.github.bitdan.alula.protocol.textOrNull
import io.github.bitdan.alula.protocol.toBase64Url
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow
import kotlinx.serialization.json.JsonArray
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** [id] is the computer's public key: the one thing about it that never changes. */
public class PairedComputer(public val id: String, public val addresses: List<String>, public val computer: Computer)

public data class PairedState(
    val isReady: Boolean = false,
    val computers: List<PairedComputer> = emptyList(),
    val selectedId: String? = null,
    /** The session last looked at, by computer. */
    val lastSessions: Map<String, String> = emptyMap(),
    /** The name of a computer that has just removed this device, until the user has seen it. */
    val removedBy: String? = null,
) {
    val selected: PairedComputer? get() = computers.find { it.id == selectedId } ?: computers.firstOrNull()
}

private const val COMPUTERS = "computers"

/** The computers this device is paired with. Lives as long as the app. */
public class PairedComputers(
    private val storage: Storage,
    private val tools: ConnectionTools,
    private val platform: Platform,
    private val appVersion: String,
) {
    private val mutableState = MutableStateFlow(PairedState())
    private var loaded: Loaded? = null
    private var isForeground = true
    private var isKeptAlive = false
    private var hasNetwork = true

    private class Loaded(val device: KeyPair, val store: Store)

    public val state: StateFlow<PairedState> = mutableState.asStateFlow()

    /** Shows the local copies first and connects after that. Throws when the system's key storage fails; may be tried again. */
    public fun load() {
        if (loaded != null) return
        val loaded = Loaded(storage.loadDevice(), storage.open(null)).also { loaded = it }
        val saved = loaded.store.readJson(COMPUTERS).fields()
        val computers = saved["computers"].list().mapNotNull { value ->
            val computer = value.fields()
            create(loaded, computer["id"].text(), computer["name"].text(), computer["addresses"].list().map { it.text() })
        }
        computers.forEach { it.computer.restore() }
        update {
            it.copy(
                isReady = true,
                computers = computers,
                selectedId = saved["selected"].textOrNull(),
                lastSessions = saved["last_sessions"].fields().mapValues { (_, key) -> key.text() },
            )
        }
        computers.forEach { it.computer.start() }
    }

    /** [onResult] is called once, unless cancelled. After success the computer is selected and connected. */
    public fun pair(link: PairingLink, deviceName: String, onResult: (PairResult) -> Unit): Cancellable {
        val loaded = checkNotNull(loaded) { "Not loaded yet" }
        return pairWith(link, loaded.device, deviceName, platform, tools) { result ->
            if (result is PairResult.Paired) add(loaded, link, result)
            onResult(result)
        }
    }

    private fun add(loaded: Loaded, link: PairingLink, result: PairResult.Paired) {
        val id = toBase64Url(link.publicKey)
        val known = state.value.computers.find { it.id == id }
        known?.computer?.stop()
        val paired = create(loaded, id, known?.computer?.state?.value?.name.orEmpty(), link.addresses) ?: return
        paired.computer.restore()
        update { state -> state.copy(computers = state.computers.filter { it.id != id } + paired, selectedId = id) }
        save()
        paired.computer.start(result.channel)
    }

    /** Deletes everything this device knows about the computer. */
    public fun forget(id: String) {
        val paired = state.value.computers.find { it.id == id } ?: return
        update { state ->
            val computers = state.computers - paired
            state.copy(computers = computers, lastSessions = state.lastSessions - id, selectedId = computers.firstOrNull()?.id)
        }
        paired.computer.destroy()
        save()
    }

    public fun select(id: String) {
        update { it.copy(selectedId = id) }
        save()
    }

    public fun rememberSession(id: String, sessionKey: String) {
        if (state.value.lastSessions[id] == sessionKey) return
        update { it.copy(lastSessions = it.lastSessions + (id to sessionKey)) }
        save()
    }

    public fun dismissRemoved(): Unit = update { it.copy(removedBy = null) }

    public fun setForeground(isForeground: Boolean, keepAlive: Boolean = false) {
        this.isForeground = isForeground
        isKeptAlive = keepAlive
        state.value.computers.forEach { it.computer.setForeground(isForeground, keepAlive) }
    }

    /** Call on every change, also from one network to another. */
    public fun setNetwork(hasNetwork: Boolean) {
        this.hasNetwork = hasNetwork
        state.value.computers.forEach { it.computer.setNetwork(hasNetwork) }
    }

    /** Null when what was saved is damaged. */
    private fun create(loaded: Loaded, id: String, name: String, addresses: List<String>): PairedComputer? {
        val computerKey = fromBase64Url(id)?.takeIf { it.size == 32 } ?: return null
        val computer = Computer(LinkOptions(addresses, computerKey, loaded.device, appVersion), name, storage.open(id), tools) {
            val removedBy = state.value.computers.find { it.id == id }?.computer?.state?.value?.name
            update { it.copy(removedBy = removedBy ?: name) }
            forget(id)
        }
        computer.setForeground(isForeground, isKeptAlive)
        computer.setNetwork(hasNetwork)
        return PairedComputer(id, addresses, computer)
    }

    private fun save() {
        val state = state.value
        val computers = state.computers.map {
            JsonObject(
                mapOf(
                    "id" to JsonPrimitive(it.id),
                    "name" to JsonPrimitive(it.computer.state.value.name),
                    "addresses" to JsonArray(it.addresses.map(::JsonPrimitive)),
                ),
            )
        }
        loaded?.store?.writeJson(
            COMPUTERS,
            record(
                "computers" to JsonArray(computers),
                "selected" to text(state.selectedId),
                "last_sessions" to JsonObject(state.lastSessions.mapValues { JsonPrimitive(it.value) }),
            ),
        )
    }

    private fun update(change: (PairedState) -> PairedState) {
        mutableState.value = change(mutableState.value)
    }
}
