package io.github.bitdan.alula.ui

import android.graphics.Color
import androidx.activity.ComponentActivity
import androidx.activity.SystemBarStyle
import androidx.activity.compose.BackHandler
import androidx.activity.compose.LocalActivity
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.bitdan.alula.AlulaApp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.platform.SharedContent

@Composable
fun Root(app: AlulaApp, shared: SharedContent?, onSharedDone: () -> Unit) {
    val settings by app.paired.state.watch { it.settings }
    val isDark = isDark(settings.colors)
    val activity = LocalActivity.current as? ComponentActivity
    // The color of the clock has to suit the app, not the system.
    LaunchedEffect(activity, isDark) {
        val style = SystemBarStyle.auto(Color.TRANSPARENT, Color.TRANSPARENT) { isDark }
        activity?.enableEdgeToEdge(style, style)
    }
    CompositionLocalProvider(
        LocalLogic provides app.logic,
        LocalUpdater provides app.updater,
        LocalAppScope provides app.scope,
        LocalPictureLoading provides settings.pictures,
    ) {
        AlulaTheme(settings) {
            Surface(Modifier.fillMaxSize(), color = palette.background, contentColor = palette.text) { Screens(app, shared, onSharedDone) }
        }
    }
}

@Composable
private fun Screens(app: AlulaApp, shared: SharedContent?, onSharedDone: () -> Unit) {
    val state by app.paired.state.collectAsState()
    val loadFailed by app.loadFailed.collectAsState()
    var isAdding by rememberSaveable { mutableStateOf(false) }
    /** The computer that something was just shared with. */
    var sharedWith by remember { mutableStateOf<String?>(null) }
    val selected = state.selected
    LaunchedEffect(state.isOpening) {
        if (!state.isOpening) return@LaunchedEffect
        isAdding = false
    }
    when {
        loadFailed -> LoadFailed(app::load)
        !state.isReady -> Unit
        selected == null || isAdding -> {
            BackHandler(enabled = selected != null) { isAdding = false }
            PairScreen(app.paired, onCancel = if (selected == null) null else ({ isAdding = false }), onPaired = { isAdding = false })
        }
        else -> Shell(
            app.paired,
            state,
            selected,
            onLook = { inView -> app.logic.post { app.background.lookAt(inView) } },
            onAddComputer = { isAdding = true },
            sharedWith,
            onSharedShown = { sharedWith = null },
        )
    }
    if (shared != null && state.isReady) {
        ShareSheet(shared, state.computers, onSharedDone) { chosen ->
            isAdding = false
            sharedWith = chosen.id
        }
    }
    state.removedBy?.let { name ->
        val dismiss = { app.logic.post(app.paired::dismissRemoved) }
        AlertDialog(
            onDismissRequest = dismiss,
            confirmButton = { PlainButton(stringResource(R.string.close), onClick = dismiss) },
            text = { Text(stringResource(R.string.removed_by, name)) },
            containerColor = palette.surface,
        )
    }
}

@Composable
private fun LoadFailed(onRetry: () -> Unit) {
    Column(Modifier.fillMaxSize().padding(24.dp), Arrangement.spacedBy(12.dp, Alignment.CenterVertically), Alignment.CenterHorizontally) {
        Text(stringResource(R.string.load_error))
        MainButton(stringResource(R.string.retry), onClick = onRetry)
    }
}
