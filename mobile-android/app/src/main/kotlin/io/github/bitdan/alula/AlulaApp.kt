package io.github.bitdan.alula

import android.app.Activity
import android.app.Application
import android.net.ConnectivityManager
import android.net.Network
import android.os.Bundle
import io.github.bitdan.alula.platform.AndroidConnectionTools
import io.github.bitdan.alula.platform.Background
import io.github.bitdan.alula.platform.KeystoreBox
import io.github.bitdan.alula.platform.LogicThread
import io.github.bitdan.alula.platform.SealedStorage
import io.github.bitdan.alula.platform.SystemFiles
import io.github.bitdan.alula.platform.SystemNotices
import io.github.bitdan.alula.platform.SystemUpdateTools
import io.github.bitdan.alula.platform.Timers
import io.github.bitdan.alula.platform.TransferFiles
import io.github.bitdan.alula.platform.deleteShared
import io.github.bitdan.alula.protocol.Platform
import io.github.bitdan.alula.sync.PairedComputers
import io.github.bitdan.alula.update.Updater
import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException
import java.util.concurrent.Executors
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Starting and connecting come first. */
private const val CHECK_AFTER = 5000L

/** Lives as long as the process, so that turning the device or closing the window ends no connection. */
class AlulaApp : Application() {
    val logic = LogicThread()

    /** For large files. With more than one, a small file need not wait for a large one. */
    private val copying = Executors.newFixedThreadPool(2)

    /** Only for [logic], except for its state. */
    val paired: PairedComputers by lazy {
        // Never in a backup, wherever the rules for backups are read or not.
        val storage = SealedStorage(File(noBackupFilesDir, "sealed-v2"), KeystoreBox()) { name ->
            TransferFiles(File(File(noBackupFilesDir, "transfers-v2"), name), SystemFiles(this), { copying.execute(it) }, logic::post)
        }
        PairedComputers(storage, AndroidConnectionTools(logic, Timers(this, logic)), Platform.Android, BuildConfig.VERSION_NAME)
    }

    val notices: SystemNotices by lazy { SystemNotices(this) }

    val background: Background by lazy { Background(this, logic, paired, notices) }

    /** For work of the windows that goes on without them. */
    val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main)

    private val windows = Windows(::setForeground)

    /** Null without the key to check releases with. */
    val updater: Updater? by lazy {
        if (BuildConfig.UPDATE_PUBLIC_KEY.isEmpty()) return@lazy null
        Updater(SystemUpdateTools(this, logic, windows::front) { paired.state.value.computers.forEach { it.computer.saveAll() } })
    }

    /** Only for [logic]. */
    private var cancelCheck: () -> Unit = {}

    private val mutableLoadFailed = MutableStateFlow(false)

    /** The system's key storage did not work. It may after the device was unlocked. */
    val loadFailed: StateFlow<Boolean> = mutableLoadFailed.asStateFlow()

    override fun onCreate() {
        super.onCreate()
        notices.setChannels()
        logic.post { paired.watcher = background }
        load()
        logic.post { updater?.start() }
        registerActivityLifecycleCallbacks(windows)
        copying.execute { deleteShared(this) }
        val connectivity = getSystemService(ConnectivityManager::class.java)
        val hasNetwork = connectivity.activeNetwork != null
        logic.post { paired.setNetwork(hasNetwork) }
        connectivity.registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            private var current: Network? = connectivity.activeNetwork

            // Called for the first network as well, which is no change.
            override fun onAvailable(network: Network) {
                if (network == current) return
                current = network
                logic.post { paired.setNetwork(true) }
            }

            override fun onLost(network: Network) {
                current = null
                logic.post { paired.setNetwork(false) }
            }
        })
    }

    private fun setForeground(isForeground: Boolean) = logic.post {
        background.setForeground(isForeground)
        cancelCheck()
        val updater = updater
        if (!isForeground || updater == null) return@post
        updater.resumed()
        cancelCheck = logic.postDelayed(CHECK_AFTER) { updater.checkIfDue() }
    }

    fun load() {
        mutableLoadFailed.value = false
        logic.post {
            try {
                paired.load()
            } catch (_: GeneralSecurityException) {
                mutableLoadFailed.value = true
            } catch (_: IOException) {
                mutableLoadFailed.value = true
            }
        }
    }
}

/** The app is in front while any of its windows is. Turning the device stops one and starts another. */
private class Windows(private val onChange: (isForeground: Boolean) -> Unit) : Application.ActivityLifecycleCallbacks {
    private var started = 0

    @Volatile
    private var last: Activity? = null

    fun front(): Activity? = last

    override fun onActivityStarted(activity: Activity) {
        last = activity
        started += 1
        if (started == 1) onChange(true)
    }

    override fun onActivityStopped(activity: Activity) {
        started -= 1
        if (last === activity) last = null
        if (started == 0 && !activity.isChangingConfigurations) onChange(false)
    }

    override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = Unit

    override fun onActivityResumed(activity: Activity) = Unit

    override fun onActivityPaused(activity: Activity) = Unit

    override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit

    override fun onActivityDestroyed(activity: Activity) = Unit
}
