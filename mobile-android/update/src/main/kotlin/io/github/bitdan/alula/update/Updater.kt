package io.github.bitdan.alula.update

import io.github.bitdan.alula.connection.Cancellable
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** How the system answered. When it installs, it usually ends the app before saying so. */
public enum class InstallResult { Done, Cancelled, OtherSigner, NoSpace, Blocked, Invalid, Failed }

public enum class UpdateProblem { Network, Damaged, NoSpace, NotAllowed, Cancelled, OtherSigner, Blocked, Failed }

public enum class UpdateCheck {
    /** There was none yet, or one nobody asked for that failed. */
    Idle,
    Checking,
    Current,
    Failed,

    /** Not signed as it should be. */
    Untrusted,
}

public enum class UpdateStep { Offered, Downloading, Checking, Ready, AskingToAllow, Installing }

public data class UpdateState(
    val check: UpdateCheck = UpdateCheck.Idle,
    /** Newer than what is installed. */
    val release: Release? = null,
    val step: UpdateStep = UpdateStep.Offered,
    /** Bytes downloaded. */
    val received: Long = 0,
    val problem: UpdateProblem? = null,
    /** "Later" was chosen for this release. The settings still show it. */
    val isHidden: Boolean = false,
)

public data class SavedUpdate(
    val checkedAt: Long = 0,
    /** As it was signed: it is verified again when it is read. */
    val manifest: String? = null,
    /** Downloaded and intact. */
    val file: String? = null,
    /** The version code "later" was chosen for. */
    val hidden: Long = 0,
)

public enum class FileCheck {
    /** Size, hash, package and version are what was published, and it has the signer of this app. */
    Good,
    Damaged,

    /** What was published, but the system would not install it over this app. */
    OtherSigner,
}

/** Everything is called and answers on one thread, and never answers in the middle of a call. */
public interface UpdateTools {
    public val versionCode: Long
    public val publicKey: String

    public fun now(): Long

    public fun load(): SavedUpdate

    public fun save(saved: SavedUpdate)

    /** Null when it did not arrive. */
    public fun fetchManifest(onResult: (String?) -> Unit)

    public fun freeSpace(): Long

    /** After it was cancelled nothing has to be reported any more. */
    public fun download(url: String, file: String, onProgress: (received: Long) -> Unit, onEnd: (isComplete: Boolean) -> Unit): Cancellable

    public fun check(file: String, release: Release, onResult: (FileCheck) -> Unit)

    /** Deletes every downloaded file but this one. */
    public fun keepOnly(file: String?)

    public fun mayInstall(): Boolean

    /** Opens the system settings where the user can allow it. */
    public fun askToAllow()

    /** The system ends the app to replace it. Everything not saved yet has to be saved here. */
    public fun install(file: String, onResult: (InstallResult) -> Unit)
}

private const val CHECK_EVERY = 24 * 60 * 60 * 1000L

/** The APK here, the system's own copy of it, and what it unpacks. */
private const val SPACE_FACTOR = 3

/** Finds, downloads and installs a newer version of the app. Every step that costs something waits for the user. */
public class Updater(private val tools: UpdateTools) {
    private val mutableState = MutableStateFlow(UpdateState())
    private var saved = SavedUpdate()
    private var download: Cancellable? = null

    /** Goes up with every attempt, so that what an earlier one still reports is ignored. */
    private var attempt = 0
    private var file: String? = null
    private var isAsked = false
    private var isStarted = false

    public val state: StateFlow<UpdateState> = mutableState.asStateFlow()

    /** Picks up what an earlier run of the app left, and deletes what is of no use any more. */
    public fun start() {
        if (isStarted) return
        isStarted = true
        saved = tools.load()
        val release = saved.manifest?.let { openManifest(it, tools.publicKey) }?.takeIf(::isNewer)
        val file = saved.file.takeIf { release != null }
        tools.keepOnly(file)
        if (release == null) return
        val isHidden = saved.hidden == release.versionCode
        update { UpdateState(release = release, step = if (file == null) UpdateStep.Offered else UpdateStep.Checking, isHidden = isHidden) }
        // The system may have emptied the cache since, which is no news to the user.
        if (file != null) verify(file, release) { giveUp(null) }
    }

    /** At most once a day, and silent unless there is something new. */
    public fun checkIfDue() {
        val since = tools.now() - saved.checkedAt
        // A clock that was set back must not put it off for longer.
        if (since !in 0 until CHECK_EVERY) check(isAsked = false)
    }

    public fun checkNow(): Unit = check(isAsked = true)

    public fun hide() {
        val release = state.value.release ?: return
        update { it.copy(isHidden = true) }
        remember { it.copy(hidden = release.versionCode) }
    }

    public fun startDownload() {
        val release = state.value.release ?: return
        if (state.value.step != UpdateStep.Offered) return
        if (tools.freeSpace() / SPACE_FACTOR < release.size) return update { it.copy(problem = UpdateProblem.NoSpace) }
        attempt += 1
        val mine = attempt
        // A name of its own: a cancelled download may still be writing to the last one.
        val file = "${release.versionCode}-${tools.now()}-$mine.apk"
        tools.keepOnly(null)
        update { it.copy(step = UpdateStep.Downloading, received = 0, problem = null, isHidden = false) }
        download = tools.download(
            release.url,
            file,
            onProgress = { received ->
                if (mine == attempt) {
                    // Never fill the device with something that cannot be right.
                    if (received > release.size) giveUp(UpdateProblem.Damaged) else update { it.copy(received = received) }
                }
            },
            onEnd = { isComplete ->
                if (mine == attempt) {
                    download = null
                    if (isComplete) {
                        update { it.copy(step = UpdateStep.Checking) }
                        verify(file, release, ::giveUp)
                    } else {
                        giveUp(if (tools.freeSpace() < release.size - state.value.received) UpdateProblem.NoSpace else UpdateProblem.Network)
                    }
                }
            },
        )
    }

    public fun cancelDownload() {
        if (state.value.step == UpdateStep.Downloading || state.value.step == UpdateStep.Checking) giveUp(null)
    }

    /** Also starts over when the system's question was left without an answer. */
    public fun install() {
        val release = state.value.release ?: return
        val file = file ?: return
        if (state.value.step !in listOf(UpdateStep.Ready, UpdateStep.AskingToAllow, UpdateStep.Installing)) return
        if (!tools.mayInstall()) return update { it.copy(step = UpdateStep.AskingToAllow, problem = null) }
        attempt += 1
        val mine = attempt
        update { it.copy(step = UpdateStep.Installing, problem = null) }
        // It may have been lying here for days.
        tools.check(file, release) { found ->
            if (mine != attempt) return@check
            problemOf(found)?.let { return@check giveUp(it) }
            tools.install(file) { result -> if (mine == attempt) installed(result) }
        }
    }

    public fun allow() {
        if (state.value.step == UpdateStep.AskingToAllow) tools.askToAllow()
    }

    /** Back in the app, maybe from the system settings. */
    public fun resumed() {
        if (state.value.step != UpdateStep.AskingToAllow) return
        if (tools.mayInstall()) install() else update { it.copy(problem = UpdateProblem.NotAllowed) }
    }

    private fun installed(result: InstallResult) {
        val problem = when (result) {
            InstallResult.Done -> return
            InstallResult.Invalid -> return giveUp(UpdateProblem.Damaged)
            InstallResult.Cancelled -> UpdateProblem.Cancelled
            InstallResult.OtherSigner -> UpdateProblem.OtherSigner
            InstallResult.NoSpace -> UpdateProblem.NoSpace
            InstallResult.Blocked -> UpdateProblem.Blocked
            InstallResult.Failed -> UpdateProblem.Failed
        }
        update { it.copy(step = UpdateStep.Ready, problem = problem) }
    }

    private fun verify(file: String, release: Release, onProblem: (UpdateProblem) -> Unit) {
        val mine = attempt
        tools.check(file, release) { found ->
            if (mine != attempt) return@check
            problemOf(found)?.let { return@check onProblem(it) }
            this.file = file
            remember { it.copy(file = file) }
            update { it.copy(step = UpdateStep.Ready) }
        }
    }

    private fun problemOf(found: FileCheck) = when (found) {
        FileCheck.Good -> null
        FileCheck.Damaged -> UpdateProblem.Damaged
        FileCheck.OtherSigner -> UpdateProblem.OtherSigner
    }

    private fun check(isAsked: Boolean) {
        val now = state.value
        // Asked for while the daily check is on its way: that one answers.
        this.isAsked = isAsked || (now.check == UpdateCheck.Checking && this.isAsked)
        if (now.check == UpdateCheck.Checking || !isIdle(now.step)) return
        update { it.copy(check = UpdateCheck.Checking) }
        remember { it.copy(checkedAt = tools.now()) }
        tools.fetchManifest(::fetched)
    }

    private fun fetched(manifest: String?) {
        val latest = manifest?.let { openManifest(it, tools.publicKey) }
        if (latest == null) {
            val why = if (manifest == null) UpdateCheck.Failed else UpdateCheck.Untrusted
            return update { it.copy(check = if (isAsked) why else UpdateCheck.Idle) }
        }
        val release = latest.takeIf(::isNewer)
        val known = state.value.release
        if (release != null && known?.versionCode == release.versionCode && known.sha256 == release.sha256) {
            // What is downloaded stays good. Only the notes may have been corrected.
            remember { it.copy(manifest = manifest) }
            return update { it.copy(check = UpdateCheck.Idle, release = release, isHidden = it.isHidden && !isAsked) }
        }
        // The user went on with the known one while this was on its way. The next check sees the new one.
        if (!isIdle(state.value.step)) return update { it.copy(check = UpdateCheck.Idle) }
        file = null
        tools.keepOnly(null)
        remember { it.copy(manifest = manifest.takeIf { release != null }, file = null) }
        update {
            UpdateState(
                check = if (release == null) UpdateCheck.Current else UpdateCheck.Idle,
                release = release,
                isHidden = !isAsked && release?.versionCode == saved.hidden,
            )
        }
    }

    /** Nothing is on its way that a newer release would get mixed up with. */
    private fun isIdle(step: UpdateStep) = step == UpdateStep.Offered || step == UpdateStep.Ready

    private fun isNewer(release: Release) = release.versionCode > tools.versionCode

    private fun giveUp(problem: UpdateProblem?) {
        attempt += 1
        download?.cancel()
        download = null
        file = null
        tools.keepOnly(null)
        remember { it.copy(file = null) }
        update { it.copy(step = UpdateStep.Offered, received = 0, problem = problem) }
    }

    private fun remember(change: (SavedUpdate) -> SavedUpdate) {
        saved = change(saved)
        tools.save(saved)
    }

    private fun update(change: (UpdateState) -> UpdateState) {
        mutableState.value = change(mutableState.value)
    }
}
