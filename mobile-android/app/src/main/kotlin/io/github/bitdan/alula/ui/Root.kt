package io.github.bitdan.alula.ui

import androidx.activity.compose.BackHandler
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
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import io.github.bitdan.alula.AlulaApp
import io.github.bitdan.alula.R

@Composable
fun Root(app: AlulaApp) {
    CompositionLocalProvider(LocalLogic provides app.logic, LocalUpdater provides app.updater) {
        AlulaTheme {
            Surface(Modifier.fillMaxSize(), color = palette.background, contentColor = palette.text) { Screens(app) }
        }
    }
}

@Composable
private fun Screens(app: AlulaApp) {
    val state by app.paired.state.collectAsState()
    val loadFailed by app.loadFailed.collectAsState()
    var isAdding by rememberSaveable { mutableStateOf(false) }
    val selected = state.selected
    LaunchedEffect(state.isOpening) { if (state.isOpening) isAdding = false }
    when {
        loadFailed -> LoadFailed(app::load)
        !state.isReady -> Unit
        selected == null || isAdding -> {
            BackHandler(enabled = selected != null) { isAdding = false }
            PairScreen(app.paired, onCancel = if (selected == null) null else ({ isAdding = false }), onPaired = { isAdding = false })
        }
        else -> Shell(app.paired, state, selected, onLook = { inView -> app.logic.post { app.background.lookAt(inView) } }, onAddComputer = { isAdding = true })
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
