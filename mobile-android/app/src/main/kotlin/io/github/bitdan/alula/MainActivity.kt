package io.github.bitdan.alula

import android.content.Intent
import android.content.res.Configuration
import android.os.Bundle
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import io.github.bitdan.alula.platform.takePlace
import io.github.bitdan.alula.ui.Root

/** Open for DevActivity, which only debug builds have. */
open class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        // A window that the system brings back has been where its intent leads.
        if (savedInstanceState == null) follow(intent)
        setContent { Root(application as AlulaApp) }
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

    /** The user may have tapped a notification. */
    private fun follow(intent: Intent) {
        val place = takePlace(intent) ?: return
        val app = application as AlulaApp
        app.logic.post { app.paired.openSession(place.computer, place.session) }
    }
}
