package io.github.bitdan.alula.update

import io.github.bitdan.alula.connection.Cancellable
import java.security.MessageDigest
import java.security.SecureRandom
import java.util.Base64
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import org.bouncycastle.math.ec.rfc8032.Ed25519
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

private const val DAY = 24 * 60 * 60 * 1000L
private val Apk = "a new version of the app".toByteArray()

private class Key {
    val private = ByteArray(Ed25519.SECRET_KEY_SIZE).also(SecureRandom()::nextBytes)
    val public: String = ByteArray(Ed25519.PUBLIC_KEY_SIZE).also { Ed25519.generatePublicKey(private, 0, it, 0) }.let(Base64.getEncoder()::encodeToString)

    fun sign(text: String): String {
        val data = text.toByteArray()
        val signature = ByteArray(Ed25519.SIGNATURE_SIZE)
        Ed25519.sign(private, 0, data, 0, data.size, signature, 0)
        return Base64.getEncoder().encodeToString(signature)
    }
}

private val key = Key()
private val otherKey = Key()

private fun hash(data: ByteArray) = MessageDigest.getInstance("SHA-256").digest(data).joinToString("") { "%02x".format(it) }

private fun payload(
    versionCode: Long = 1_002_000,
    notes: String = "new",
    url: String = "https://example.com/a.apk",
    size: Int = Apk.size,
    sha256: String = hash(Apk),
) = JsonObject(
    mapOf(
        "versionCode" to JsonPrimitive(versionCode),
        "version" to JsonPrimitive("$versionCode"),
        "notes" to JsonObject(mapOf("zh" to JsonPrimitive("新"), "en" to JsonPrimitive(notes))),
        "url" to JsonPrimitive(url),
        "size" to JsonPrimitive(size),
        "sha256" to JsonPrimitive(sha256),
    ),
).toString()

private fun envelope(payload: String, signature: String) =
    JsonObject(mapOf("payload" to JsonPrimitive(payload), "signature" to JsonPrimitive(signature))).toString()

private fun manifest(payload: String = payload(), signer: Key = key) = envelope(payload, signer.sign("alula-mobile-update/1\n$payload"))

class ManifestTest {
    @Test
    fun `is read when signed with the key`() {
        val release = openManifest(manifest(), key.public)
        assertEquals(Release(1_002_000, "1002000", "新", "new", "https://example.com/a.apk", Apk.size.toLong(), hash(Apk)), release)
    }

    @Test
    fun `is refused with another key, or none`() {
        assertNull(openManifest(manifest(signer = otherKey), key.public))
        assertNull(openManifest(manifest(), ""))
    }

    @Test
    fun `is refused after any change, or signed for something else`() {
        val payload = payload()
        val signature = key.sign("alula-mobile-update/1\n$payload")
        assertNotNull(openManifest(envelope(payload, signature), key.public))
        assertNull(openManifest(envelope(payload.replace("1002000", "1002001"), signature), key.public))
        assertNull(openManifest(envelope("$payload ", signature), key.public))
        assertNull(openManifest(envelope(payload, signature.replaceFirstChar { if (it == 'A') 'B' else 'A' }), key.public))
        assertNull(openManifest(envelope(payload, key.sign(payload)), key.public))
    }

    @Test
    fun `is refused when it makes no sense`() {
        val texts = listOf("", "null", "[]", "{}", "<html>", """{"payload":1,"signature":2}""")
        val payloads = listOf("", "{}", payload(versionCode = 0), payload(size = 0), payload(url = "file:///a.apk"), payload(sha256 = "abc"))
        (texts + payloads.map { manifest(it) }).forEach { assertNull(it, openManifest(it, key.public)) }
    }
}

/** A device: its files survive the app, everything else is new with every start. */
private class Device {
    val files = HashMap<String, ByteArray>()
    var saved = SavedUpdate()
    var now = 1_000_000_000_000
    var served: String? = manifest()

    /** What arrives. Null when the connection breaks. */
    var apk: ByteArray? = Apk
    var space = 1_000_000L
    var mayInstall = true
    var isOtherSigner = false
    var answer = InstallResult.Cancelled
    var installed = 1_000_000L
    val log = ArrayList<String>()

    /** Answers never come in the middle of a call. */
    private val later = ArrayDeque<() -> Unit>()

    fun settle() {
        while (true) later.removeFirstOrNull()?.invoke() ?: return
    }

    fun start() = Updater(Tools()).also { it.start() }

    private inner class Tools : UpdateTools {
        override val versionCode = installed
        override val publicKey = key.public

        override fun now(): Long {
            now += 1
            return now
        }

        override fun load() = saved

        override fun save(saved: SavedUpdate) {
            this@Device.saved = saved
        }

        override fun fetchManifest(onResult: (String?) -> Unit) {
            log += "check"
            later += { onResult(served) }
        }

        override fun freeSpace() = space

        override fun download(url: String, file: String, onProgress: (Long) -> Unit, onEnd: (Boolean) -> Unit): Cancellable {
            log += "download"
            // Like the real one may, this still reports after it was cancelled.
            later += {
                val data = apk
                onProgress((data?.size ?: 1).toLong())
                if (data != null) files[file] = data
                onEnd(data != null)
            }
            return Cancellable { log += "cancel" }
        }

        override fun check(file: String, release: Release, onResult: (FileCheck) -> Unit) {
            later += {
                val data = files[file]
                val isIntact = data != null && data.size.toLong() == release.size && hash(data) == release.sha256
                onResult(if (!isIntact) FileCheck.Damaged else if (isOtherSigner) FileCheck.OtherSigner else FileCheck.Good)
            }
        }

        override fun keepOnly(file: String?) {
            files.keys.retainAll { it == file }
        }

        override fun mayInstall() = mayInstall

        override fun askToAllow() {
            log += "settings"
        }

        override fun install(file: String, onResult: (InstallResult) -> Unit) {
            log += "install"
            later += { onResult(answer) }
        }
    }
}

class UpdaterTest {
    private val device = Device()
    private var updater = device.start()
    private val state get() = updater.state.value

    private fun act(action: Updater.() -> Unit) {
        updater.action()
        device.settle()
    }

    private fun restart() {
        updater = device.start()
        device.settle()
    }

    private fun offer() = act { checkIfDue() }

    private fun download() {
        offer()
        act { startDownload() }
        assertEquals(UpdateStep.Ready, state.step)
        device.log.clear()
    }

    @Test
    fun `checks once a day, also across restarts`() {
        offer()
        offer()
        restart()
        offer()
        assertEquals(listOf("check"), device.log)
        device.now += DAY
        offer()
        assertEquals(2, device.log.size)
        // Not put off by a clock that was set back.
        device.now -= 30 * DAY
        offer()
        assertEquals(3, device.log.size)
    }

    @Test
    fun `offers only what is newer`() {
        for (installed in listOf(1_002_000L, 1_002_001L)) {
            device.installed = installed
            restart()
            act { checkNow() }
            assertEquals(UpdateState(check = UpdateCheck.Current), state)
        }
    }

    @Test
    fun `says what went wrong only when asked`() {
        device.served = null
        offer()
        assertEquals(UpdateCheck.Idle, state.check)
        act { checkNow() }
        assertEquals(UpdateCheck.Failed, state.check)
        device.served = manifest(signer = otherKey)
        act { checkNow() }
        assertEquals(UpdateCheck.Untrusted, state.check)
        assertNull(state.release)
    }

    @Test
    fun `asking while the daily check is on its way gets its answer`() {
        device.served = null
        updater.checkIfDue()
        act { checkNow() }
        assertEquals(listOf("check"), device.log)
        assertEquals(UpdateCheck.Failed, state.check)
    }

    @Test
    fun `hides a release until there is another, or it is asked for`() {
        offer()
        act { hide() }
        restart()
        assertTrue(state.isHidden)
        assertNotNull(state.release)
        device.now += DAY
        offer()
        assertTrue(state.isHidden)
        act { checkNow() }
        assertFalse(state.isHidden)
        act { hide() }
        device.served = manifest(payload(versionCode = 1_003_000, sha256 = "a".repeat(64)))
        device.now += DAY
        offer()
        assertFalse(state.isHidden)
        assertEquals(1_003_000L, state.release?.versionCode)
    }

    @Test
    fun `does not trust what was saved without its signature`() {
        device.saved = SavedUpdate(checkedAt = device.now, manifest = manifest(signer = otherKey))
        restart()
        assertNull(state.release)
    }

    @Test
    fun `downloads and installs only when told to`() {
        offer()
        assertEquals(listOf("check"), device.log)
        act { startDownload() }
        assertEquals(UpdateStep.Ready, state.step)
        assertEquals(listOf("check", "download"), device.log)
    }

    @Test
    fun `a cancelled download can be started again, and what it still reports is ignored`() {
        offer()
        updater.startDownload()
        updater.cancelDownload()
        assertEquals(UpdateStep.Offered, state.step)
        assertNull(state.problem)
        act { startDownload() }
        assertEquals(UpdateStep.Ready, state.step)
        restart()
        assertEquals(UpdateStep.Ready, state.step)
        assertEquals(1, device.files.size)
    }

    @Test
    fun `an interrupted download can be tried again`() {
        offer()
        device.apk = null
        act { startDownload() }
        assertEquals(UpdateStep.Offered to UpdateProblem.Network, state.step to state.problem)
        device.apk = Apk
        act { startDownload() }
        assertEquals(UpdateStep.Ready to null, state.step to state.problem)
    }

    @Test
    fun `deletes a file that is not what was published`() {
        offer()
        for (apk in listOf("A new version of the app".toByteArray(), Apk.copyOf(3), Apk + Apk)) {
            device.apk = apk
            act { startDownload() }
            assertEquals(UpdateStep.Offered to UpdateProblem.Damaged, state.step to state.problem)
        }
        device.apk = Apk
        device.isOtherSigner = true
        act { startDownload() }
        assertEquals(UpdateStep.Offered to UpdateProblem.OtherSigner, state.step to state.problem)
        assertTrue(device.files.isEmpty())
    }

    @Test
    fun `does not download without space`() {
        offer()
        device.space = Apk.size * 2L
        act { startDownload() }
        assertEquals(UpdateProblem.NoSpace, state.problem)
        assertEquals(listOf("check"), device.log)
    }

    @Test
    fun `a downloaded file is still there after a restart, unless it was changed`() {
        download()
        restart()
        assertEquals(UpdateStep.Ready, state.step)
        device.files.replaceAll { _, _ -> "something else".toByteArray() }
        restart()
        assertEquals(UpdateStep.Offered to null, state.step to state.problem)
        assertTrue(device.files.isEmpty())
    }

    @Test
    fun `corrected notes keep the file, a newer release does not`() {
        download()
        device.served = manifest(payload(notes = "corrected"))
        act { checkNow() }
        assertEquals(UpdateStep.Ready to "corrected", state.step to state.release?.notesEn)
        device.served = manifest(payload(versionCode = 1_003_000, sha256 = "a".repeat(64)))
        act { checkNow() }
        assertEquals(UpdateStep.Offered to 1_003_000L, state.step to state.release?.versionCode)
        assertTrue(device.files.isEmpty())
    }

    @Test
    fun `is over once installed`() {
        download()
        device.installed = 1_002_000
        restart()
        assertNull(state.release)
        assertTrue(device.files.isEmpty())
    }

    @Test
    fun `asks for permission, and goes on once back with it`() {
        download()
        device.mayInstall = false
        act { install() }
        assertEquals(UpdateStep.AskingToAllow, state.step)
        act { allow() }
        act { resumed() }
        assertEquals(UpdateProblem.NotAllowed, state.problem)
        assertEquals(listOf("settings"), device.log)
        device.mayInstall = true
        act { resumed() }
        assertEquals(listOf("settings", "install"), device.log)
    }

    @Test
    fun `can be tried again when the system did not install it`() {
        download()
        for ((answer, problem) in listOf(InstallResult.Cancelled to UpdateProblem.Cancelled, InstallResult.OtherSigner to UpdateProblem.OtherSigner, InstallResult.Blocked to UpdateProblem.Blocked, InstallResult.Failed to UpdateProblem.Failed)) {
            device.answer = answer
            act { install() }
            assertEquals(UpdateStep.Ready to problem, state.step to state.problem)
        }
    }

    @Test
    fun `never installs a file that was changed since`() {
        download()
        device.files.replaceAll { _, _ -> "something else".toByteArray() }
        act { install() }
        assertEquals(UpdateStep.Offered to UpdateProblem.Damaged, state.step to state.problem)
        assertTrue("install" !in device.log)
    }
}
