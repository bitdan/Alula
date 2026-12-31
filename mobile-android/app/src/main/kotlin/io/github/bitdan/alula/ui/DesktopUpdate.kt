package io.github.bitdan.alula.ui

import android.content.Context
import androidx.compose.foundation.layout.*
import androidx.compose.material3.*
import androidx.compose.runtime.*
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.core.content.edit
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.DesktopUpdate
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.PairedComputer
import kotlinx.coroutines.delay

@Composable
fun DesktopUpdateCard(paired: PairedComputer) {
    val logic = LocalLogic.current
    val resources = LocalResources.current
    val device = paired.computer
    val online by device.state.watch { it.status == LinkStatus.Online }
    val allowed by device.state.watch { it.access == Access.FullAuto }
    val prefs = LocalContext.current.getSharedPreferences("desktop_updates", Context.MODE_PRIVATE)
    var update by remember { mutableStateOf<DesktopUpdate?>(null) }
    var dialog by remember { mutableStateOf("") }
    var command by remember { mutableStateOf("" to "") }
    var pending by remember { mutableStateOf(prefs.getString(paired.id, "").orEmpty()) }
    var message by remember { mutableStateOf("") }
    var loading by remember { mutableStateOf(false) }

    fun track(target: String) {
        pending = target
        prefs.edit {
            putString(paired.id, target)
            putLong("time:" + paired.id, System.currentTimeMillis())
        }
    }

    var request by remember { mutableIntStateOf(0) }
    LaunchedEffect(online, request) {
        var (action, confirmed) = command
        command = "" to ""
        if (!online) dialog = ""
        loading = true
        message = ""
        var polls = 0
        try {
            while (true) {
                if (pending.isNotEmpty()) {
                    if (System.currentTimeMillis() - prefs.getLong("time:" + paired.id, 0) > 120000) {
                        message = resources.getString(R.string.du_timeout)
                        track("")
                        break
                    }
                    if (!online) {
                        delay(1500)
                        continue
                    }
                } else if (!online) break
                if (action == "restart") track(confirmed)
                val sent = action.ifEmpty { "status" }
                val target = if (sent == "restart" || sent == "prepare") confirmed else ""
                val result = logic.ask<Answer<DesktopUpdate>> { device.desktopUpdate(sent, target, it) }
                action = "status"
                if (result is Answer.Failed) {
                    if (sent == "restart" && result.result != ActionResult.Lost) track("")
                    if (pending.isEmpty()) {
                        message = describe(result.result, resources)
                        break
                    }
                } else if (result is Answer.Got) {
                    val value = result.value
                    update = value
                    if (pending.isNotEmpty()) {
                        if (value.current == pending) {
                            track("")
                            message = resources.getString(R.string.du_success)
                            break
                        }
                        if (sent == "restart" && value.state != "restarting") {
                            track("")
                            break
                        }
                    } else if (confirmed.isNotEmpty()) {
                        if (value.target != confirmed || value.state !in listOf("downloading", "ready")) break
                        if (value.state == "ready") {
                            action = "restart"
                            continue
                        }
                    } else if (value.state !in listOf("checking", "downloading")) {
                        if (value.state !in listOf("found", "ready") || value.notes.isNotEmpty() || polls >= 6) break
                        loading = false
                    }
                }
                if (++polls > 600) {
                    message = resources.getString(R.string.du_timeout)
                    break
                }
                delay(1500)
            }
        } finally {
            loading = false
        }
    }

    val info = update
    val state = when {
        pending.isNotEmpty() -> "restarting"
        !online -> "offline"
        else -> info?.state ?: "checking"
    }
    val install = state in listOf("found", "ready", "busy") && !info?.target.isNullOrEmpty()
    Column(Modifier.fillMaxWidth().padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(verticalAlignment = Alignment.CenterVertically) {
            Icon(painterResource(R.drawable.ic_computer), null, Modifier.size(24.dp), tint = MaterialTheme.colorScheme.primary)
            Spacer(Modifier.width(10.dp))
            Text(stringResource(R.string.du_title), Modifier.weight(1f), style = MaterialTheme.typography.titleMedium)
            TextButton(enabled = online && !loading, onClick = { command = "check" to ""; request++ }) {
                Text(stringResource(R.string.du_check))
            }
        }
        if (info != null && info.current.isNotEmpty()) {
            Row(verticalAlignment = Alignment.CenterVertically) {
                Text("v" + info.current, color = palette.muted)
                if (info.target.isNotEmpty()) Text("  →  v" + info.target, style = MaterialTheme.typography.titleLarge)
            }
        }
        Text(message.ifEmpty { stringResource(when (state) {
            "busy" -> R.string.du_busy
            "manual" -> R.string.du_manual
            "failed" -> R.string.du_failed
            "checking" -> R.string.du_checking
            "downloading" -> R.string.du_downloading
            "latest" -> R.string.du_latest
            "found" -> R.string.du_found
            "ready" -> R.string.du_ready
            "restarting" -> R.string.du_restarting
            "offline" -> R.string.du_offline
            "off" -> R.string.du_off
            "idle" -> R.string.du_idle
            else -> R.string.du_failed
        }) + if (state == "downloading") " ${info?.progress}%" else "" })
        if (info != null && info.notes.isNotBlank()) {
            GroupLine()
            Text(stringResource(R.string.du_notes), style = MaterialTheme.typography.labelLarge)
            Text(info.notes, style = MaterialTheme.typography.bodySmall)
        }
        if (install && !allowed) Text(stringResource(R.string.du_access))
        if (install && allowed) Button(
            onClick = { dialog = info.target },
            enabled = !loading,
            modifier = Modifier.fillMaxWidth(),
        ) { Text(stringResource(R.string.du_install)) }
    }
    if (dialog.isNotEmpty()) AlertDialog(
        onDismissRequest = { dialog = "" },
        title = { Text(stringResource(R.string.du_install) + " · v" + dialog) },
        text = { Text(nameOf(paired) + "\n" + stringResource(R.string.du_confirm)) },
        confirmButton = {
            TextButton(onClick = { command = "prepare" to dialog; request++; dialog = "" }) {
                Text(stringResource(R.string.du_install))
            }
        },
        dismissButton = { TextButton(onClick = { dialog = "" }) { Text(stringResource(R.string.cancel)) } },
    )
}
