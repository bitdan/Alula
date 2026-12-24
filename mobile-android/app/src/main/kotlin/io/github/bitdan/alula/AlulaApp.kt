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
import io.github.bitdan.alula.platform.SystemNotices
import io.github.bitdan.alula.platform.Timers
import io.github.bitdan.alula.protocol.Platform
import io.github.bitdan.alula.sync.PairedComputers
import java.io.File
import java.io.IOException
import java.security.GeneralSecurityException
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/** Lives as long as the process, so that turning the device or closing the window ends no connection. */
class AlulaApp : Application() {
    val logic = LogicThread()

    /** Only for [logic], except for its state. */
    val paired: PairedComputers by lazy {
        // Never in a backup, wherever the rules for backups are read or not.
        val storage = SealedStorage(File(noBackupFilesDir, "sealed"), KeystoreBox())
        PairedComputers(storage, AndroidConnectionTools(logic, Timers(this, logic)), Platform.Android, BuildConfig.VERSION_NAME)
    }

    val notices: SystemNotices by lazy { SystemNotices(this) }

    val background: Background by lazy { Background(this, logic, paired, notices) }

    private val mutableLoadFailed = MutableStateFlow(false)

    /** The system's key storage did not work. It may after the device was unlocked. */
    val loadFailed: StateFlow<Boolean> = mutableLoadFailed.asStateFlow()

    override fun onCreate() {
        super.onCreate()
        notices.setChannels()
        logic.post { paired.watcher = background }
        load()
        registerActivityLifecycleCallbacks(ForegroundWatch { isForeground -> logic.post { background.setForeground(isForeground) } })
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
private class ForegroundWatch(private val onChange: (Boolean) -> Unit) : Application.ActivityLifecycleCallbacks {
    private var started = 0

    override fun onActivityStarted(activity: Activity) {
        started += 1
        if (started == 1) onChange(true)
    }

    override fun onActivityStopped(activity: Activity) {
        started -= 1
        if (started == 0 && !activity.isChangingConfigurations) onChange(false)
    }

    override fun onActivityCreated(activity: Activity, savedInstanceState: Bundle?) = Unit

    override fun onActivityResumed(activity: Activity) = Unit

    override fun onActivityPaused(activity: Activity) = Unit

    override fun onActivitySaveInstanceState(activity: Activity, outState: Bundle) = Unit

    override fun onActivityDestroyed(activity: Activity) = Unit
}
