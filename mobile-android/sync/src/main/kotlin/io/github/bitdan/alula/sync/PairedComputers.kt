package io.github.bitdan.alula.sync

import io.github.bitdan.alula.connection.Cancellable
import io.github.bitdan.alula.connection.ConnectionTools
import io.github.bitdan.alula.connection.LinkOptions
import io.github.bitdan.alula.connection.PairResult
import io.github.bitdan.alula.connection.ProbeOutcome
import io.github.bitdan.alula.connection.ProbeResult
import io.github.bitdan.alula.connection.pairWith
import io.github.bitdan.alula.connection.probe
import io.github.bitdan.alula.protocol.KeyPair
import io.github.bitdan.alula.protocol.PairingLink
import io.github.bitdan.alula.protocol.Platform
import io.github.bitdan.alula.protocol.count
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
import kotlinx.serialization.json.JsonElement
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive

/** [id] is the computer's public key: the one thing about it that never changes. */
public class PairedComputer(public val id: String, public val knownAddresses: List<KnownAddress>, public val computer: Computer) {
    public val addresses: List<String> get() = knownAddresses.map { it.address }
}

public data class PairedSettings(
    /** Stay connected in the background, to notify. Only where the system lets an app do that. */
    val staysConnected: Boolean = true,
    /** Notify when an agent is done as well, not only when it needs the user or failed. */
    val notifiesDone: Boolean = true,
    /** Notify when a file or text from a computer has arrived. */
    val notifiesReceived: Boolean = true,
    val colors: ColorChoice = ColorChoice.System,
    val textSize: TextSize = TextSize.Usual,
    val pictures: PictureLoading = PictureLoading.Always,
)

/** [id] is how it is saved. */
public enum class ColorChoice(public val id: String) { System("system"), Light("light"), Dark("dark") }

public enum class TextSize(public val id: String) { Usual("usual"), Large("large"), Largest("largest") }

/** When the pictures of a conversation come by themselves. Otherwise one tap gets each. */
public enum class PictureLoading(public val id: String) { Always("always"), Wifi("wifi"), Never("never") }

public data class PairedState(
    val isReady: Boolean = false,
    val computers: List<PairedComputer> = emptyList(),
    val selectedId: String? = null,
    /** The session last looked at, by computer. */
    val lastSessions: Map<String, String> = emptyMap(),
    /** The name of a computer that has just removed this device, until the user has seen it. */
    val removedBy: String? = null,
    /** The user came for the selected session, from a notification. True until it is in front of them. */
    val isOpening: Boolean = false,
    /** While [isOpening]: it was about something from the computer itself, not about a session. */
    val opensComputer: Boolean = false,
    val settings: PairedSettings = PairedSettings(),
    /** Local read cursor for incoming transfers from each computer. */
    val seenReceived: Map<String, Long> = emptyMap(),
) {
    val selected: PairedComputer? get() = computers.find { it.id == selectedId } ?: computers.firstOrNull()
}

/** Hears of every change, on the thread of the logic. */
public interface PairedWatcher {
    public fun changed(computer: PairedComputer)

    /** No longer paired. */
    public fun removed(id: String)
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

    public var watcher: PairedWatcher? = null

    private class Loaded(val device: KeyPair, val store: Store)

    public val state: StateFlow<PairedState> = mutableState.asStateFlow()

    /** Shows the local copies first and connects after that. Throws when the system's key storage fails; may be tried again. */
    public fun load() {
        if (loaded != null) return
        val loaded = Loaded(storage.loadDevice(), storage.open(null)).also { loaded = it }
        val saved = loaded.store.readJson(COMPUTERS).fields()
        val computers = saved["computers"].list().mapNotNull { value ->
            val computer = value.fields()
            create(loaded, computer["id"].text(), computer["name"].text(), decodeKnownAddresses(computer["addresses"]))
        }
        computers.forEach { it.computer.restore() }
        val seen = saved["seen_received"].fields()
        update {
            it.copy(
                isReady = true,
                computers = computers,
                selectedId = saved["selected"].textOrNull(),
                lastSessions = saved["last_sessions"].fields().mapValues { (_, key) -> key.text() },
                settings = decodeSettings(saved["settings"].fields()),
                seenReceived = computers.associate { it.id to it.computer.transfers.restoreSeen(seen[it.id]?.count()) },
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
        val addresses = afterListing(known?.knownAddresses.orEmpty(), result.channel.address, link.addresses)
        val paired = create(loaded, id, known?.computer?.state?.value?.name.orEmpty(), addresses) ?: return
        paired.computer.restore()
        paired.computer.transfers.restoreSeen(state.value.seenReceived[id])
        update { state -> state.copy(computers = state.computers.filter { it.id != id } + paired, selectedId = id) }
        save()
        paired.computer.start(result.channel)
    }

    /** Deletes everything this device knows about the computer. */
    public fun forget(id: String) {
        val paired = state.value.computers.find { it.id == id } ?: return
        update { state ->
            val computers = state.computers - paired
            state.copy(computers = computers, lastSessions = state.lastSessions - id, seenReceived = state.seenReceived - id, selectedId = computers.firstOrNull()?.id)
        }
        paired.computer.destroy()
        watcher?.removed(id)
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

    /** The user has the chat with the computer in front of them. */
    public fun markReceivedSeen(id: String) {
        val latest = latestReceived(state.value.computers.find { it.id == id } ?: return)
        if (latest <= (state.value.seenReceived[id] ?: 0)) return
        update { it.copy(seenReceived = it.seenReceived + (id to latest)) }
        save()
    }

    /** From a notification. The session may be gone by now; its computer is shown all the same. */
    public fun openSession(id: String, sessionKey: String) {
        if (state.value.computers.none { it.id == id }) return
        update { it.copy(selectedId = id, lastSessions = it.lastSessions + (id to sessionKey), isOpening = true, opensComputer = false) }
        save()
    }

    /** From a notification about something the computer sent. */
    public fun openComputer(id: String) {
        if (state.value.computers.none { it.id == id }) return
        update { it.copy(selectedId = id, isOpening = true, opensComputer = true) }
        save()
    }

    public fun sessionOpened(): Unit = update { it.copy(isOpening = false, opensComputer = false) }

    public fun changeSettings(change: (PairedSettings) -> PairedSettings) {
        update { it.copy(settings = change(it.settings)) }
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

    /** Whether the computer answers at [address]. Null when it is not paired, and [onResult] is never called then. */
    internal fun probe(id: String, address: String, onResult: (ProbeResult) -> Unit): Cancellable? {
        val computerKey = fromBase64Url(id) ?: return null
        val device = loaded?.device ?: return null
        if (!hasNetwork) return tools.after(0) { onResult(ProbeResult(ProbeOutcome.NoNetwork, 0)) }
        return probe(address, computerKey, device, tools) { result ->
            // The network may have gone meanwhile. Then it is not the address that failed.
            onResult(if (hasNetwork || result.outcome == ProbeOutcome.Works) result else result.copy(outcome = ProbeOutcome.NoNetwork))
        }
    }

    /** Null when what was saved is damaged. */
    private fun create(loaded: Loaded, id: String, name: String, addresses: List<KnownAddress>): PairedComputer? {
        val computerKey = fromBase64Url(id)?.takeIf { it.size == 32 } ?: return null
        val options = LinkOptions(addresses.map { it.address }, computerKey, loaded.device, appVersion)
        val computer = Computer(options, name, storage.open(id), storage.files(id), tools) {
            val removedBy = state.value.computers.find { it.id == id }?.computer?.state?.value?.name
            update { it.copy(removedBy = removedBy ?: name) }
            forget(id)
        }
        computer.setForeground(isForeground, isKeptAlive)
        computer.setNetwork(hasNetwork)
        computer.onAddresses = { change -> changeAddresses(id, change) }
        return watched(PairedComputer(id, addresses, computer))
    }

    private fun watched(paired: PairedComputer): PairedComputer {
        paired.computer.onChange = { watcher?.changed(paired) }
        return paired
    }

    internal fun changeAddresses(id: String, change: (List<KnownAddress>) -> List<KnownAddress>) {
        val paired = state.value.computers.find { it.id == id } ?: return
        val addresses = change(paired.knownAddresses)
        if (addresses == paired.knownAddresses) return
        val changed = watched(PairedComputer(id, addresses, paired.computer))
        changed.computer.setAddresses(changed.addresses)
        update { state -> state.copy(computers = state.computers.map { if (it.id == id) changed else it }) }
        save()
    }

    private fun latestReceived(paired: PairedComputer): Long = paired.computer.transfers.state.value.received.maxOfOrNull { it.receivedOrder } ?: 0

    private fun save() {
        val state = state.value
        val computers = state.computers.map {
            JsonObject(
                mapOf(
                    "id" to JsonPrimitive(it.id),
                    "name" to JsonPrimitive(it.computer.state.value.name),
                    "addresses" to encodeAddresses(it.knownAddresses),
                ),
            )
        }
        loaded?.store?.writeJson(
            COMPUTERS,
            record(
                "computers" to JsonArray(computers),
                "selected" to text(state.selectedId),
                "last_sessions" to JsonObject(state.lastSessions.mapValues { JsonPrimitive(it.value) }),
                "settings" to encodeSettings(state.settings),
                "seen_received" to JsonObject(state.seenReceived.mapValues { JsonPrimitive(it.value) }),
            ),
        )
    }

    private fun update(change: (PairedState) -> PairedState) {
        mutableState.value = change(mutableState.value)
    }
}

private fun encodeSettings(settings: PairedSettings) =
    record(
        "stays_connected" to JsonPrimitive(settings.staysConnected),
        "notifies_done" to JsonPrimitive(settings.notifiesDone),
        "notifies_received" to JsonPrimitive(settings.notifiesReceived),
        "colors" to JsonPrimitive(settings.colors.id),
        "text_size" to JsonPrimitive(settings.textSize.id),
        "pictures" to JsonPrimitive(settings.pictures.id),
    )

/** What was never saved is on. */
private fun decodeSettings(saved: Map<String, JsonElement>) = PairedSettings(
    staysConnected = saved["stays_connected"] != JsonPrimitive(false),
    notifiesDone = saved["notifies_done"] != JsonPrimitive(false),
    notifiesReceived = saved["notifies_received"] != JsonPrimitive(false),
    colors = ColorChoice.entries.find { it.id == saved["colors"].text() } ?: ColorChoice.System,
    textSize = TextSize.entries.find { it.id == saved["text_size"].text() } ?: TextSize.Usual,
    pictures = PictureLoading.entries.find { it.id == saved["pictures"].text() } ?: PictureLoading.Always,
)
