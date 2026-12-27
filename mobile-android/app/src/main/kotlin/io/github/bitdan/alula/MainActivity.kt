package io.github.bitdan.alula

import android.content.Intent
import android.content.res.Configuration
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import io.github.bitdan.alula.platform.SharedContent
import io.github.bitdan.alula.platform.takePlace
import io.github.bitdan.alula.platform.takeShared
import io.github.bitdan.alula.ui.Root

/** Open for DevActivity, which only debug builds have. */
open class MainActivity : ComponentActivity() {
    /** What another app shares, until the user has said where it goes. */
    private var shared by mutableStateOf<SharedContent?>(null)

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        // A window that the system brings back has been where its intent leads.
        if (savedInstanceState == null) follow(intent)
        setContent { Root(application as AlulaApp, shared, onSharedDone = { shared = null }) }
    }

    // The window stays when the device turns dark, and with it the color of the clock.
    override fun onConfigurationChanged(newConfig: Configuration) {
        super.onConfigurationChanged(newConfig)
        enableEdgeToEdge()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        follow(intent)
    }

    /** The user may have tapped a notification, or shared something from another app. */
    private fun follow(intent: Intent) {
        takeShared(this, intent)?.let { shared = it }
        val place = takePlace(intent) ?: return
        val app = application as AlulaApp
        app.logic.post { app.paired.openSession(place.computer, place.session) }
    }
}
