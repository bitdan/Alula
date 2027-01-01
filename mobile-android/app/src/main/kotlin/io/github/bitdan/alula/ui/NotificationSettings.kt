package io.github.bitdan.alula.ui

import android.Manifest.permission.POST_NOTIFICATIONS
import android.content.Context
import android.content.pm.PackageManager.PERMISSION_GRANTED
import android.os.Build
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.contract.ActivityResultContracts.RequestPermission
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.toggleable
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.compose.LifecycleResumeEffect
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.platform.askForBackground
import io.github.bitdan.alula.platform.openNotificationSettings
import io.github.bitdan.alula.platform.readBackgroundLimits
import io.github.bitdan.alula.sync.PairedComputers
import io.github.bitdan.alula.sync.PairedSettings

/** Asks once for as long as the window lives. The system stops asking by itself when the user keeps refusing. */
@Composable
fun AskToNotify(settings: PairedSettings, onAnswer: () -> Unit = {}) {
    val context = LocalContext.current
    var wasAsked by rememberSaveable { mutableStateOf(false) }
    val launcher = rememberLauncherForActivityResult(RequestPermission()) { onAnswer() }
    LaunchedEffect(settings.staysConnected) {
        if (!settings.staysConnected || wasAsked || mayNotify(context)) return@LaunchedEffect
        wasAsked = true
        launcher.launch(POST_NOTIFICATIONS)
    }
}

/** Before Android 13 there was nothing to ask for. */
private fun mayNotify(context: Context) = Build.VERSION.SDK_INT < 33 || context.checkSelfPermission(POST_NOTIFICATIONS) == PERMISSION_GRANTED

@Composable
fun NotificationSettings(paired: PairedComputers, settings: PairedSettings) {
    val logic = LocalLogic.current
    val context = LocalContext.current
    var limits by remember { mutableStateOf(readBackgroundLimits(context)) }
    LifecycleResumeEffect(context) {
        limits = readBackgroundLimits(context)
        onPauseOrDispose {}
    }
    AskToNotify(settings) { limits = readBackgroundLimits(context) }

    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Group {
            SwitchRow(stringResource(R.string.stays_connected), isOn = settings.staysConnected) { isOn ->
                logic.post { paired.changeSettings { it.copy(staysConnected = isOn) } }
            }
            if (settings.staysConnected) {
                GroupLine()
                SwitchRow(stringResource(R.string.notifies_done), isOn = settings.notifiesDone) { isOn ->
                    logic.post { paired.changeSettings { it.copy(notifiesDone = isOn) } }
                }
                GroupLine()
                SwitchRow(stringResource(R.string.notifies_received), isOn = settings.notifiesReceived) { isOn ->
                    logic.post { paired.changeSettings { it.copy(notifiesReceived = isOn) } }
                }
            }
        }
        var diagnostics by rememberSaveable { mutableStateOf(false) }
        Group {
            if (settings.staysConnected) {
                GroupRow(
                    stringResource(R.string.open_notification_settings),
                    note = if (limits.canNotify) null else stringResource(R.string.notifications_blocked),
                ) { openNotificationSettings(context) }
                GroupLine()
                if (limits.isLimited) {
                    GroupRow(stringResource(R.string.allow_background), note = stringResource(R.string.background_limited)) {
                        askForBackground(context)
                    }
                    GroupLine()
                }
            }
            GroupRow(
                stringResource(R.string.notification_status),
                icon = if (diagnostics) R.drawable.ic_unfolded else R.drawable.ic_folded,
            ) { diagnostics = !diagnostics }
        }
        if (diagnostics) {
            val state by paired.state.collectAsState()
            if (state.computers.isEmpty()) Hint(stringResource(R.string.notice_unpaired))
            for (one in state.computers) {
                val computer by one.computer.state.collectAsState()
                val reason = when {
                    computer.status != LinkStatus.Online -> R.string.notice_disconnected
                    computer.isPresent -> R.string.notice_present
                    else -> R.string.notice_away
                }
                Hint(computer.name + " · " + stringResource(reason))
            }
            if (settings.staysConnected) {
                Hint(stringResource(R.string.stays_connected_hint))
                // Its own battery manager stops apps all the same, and does not tell them.
                if (Build.MANUFACTURER.equals("vivo", ignoreCase = true)) Hint(stringResource(R.string.background_vivo))
            }
        }
    }
}

@Composable
fun SwitchRow(label: String, isOn: Boolean, note: String? = null, enabled: Boolean = true, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.toggleable(isOn, enabled, role = Role.Switch, onValueChange = onChange).fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 14.dp, vertical = 8.dp),
        Arrangement.spacedBy(10.dp),
        Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(label, fontSize = 16.sp, lineHeight = 22.sp)
            if (note != null) Text(note, color = palette.muted, fontSize = 13.sp, lineHeight = 18.sp)
        }
        val colors = SwitchDefaults.colors(
            uncheckedThumbColor = palette.muted,
            uncheckedTrackColor = palette.grouped,
            uncheckedBorderColor = palette.muted,
        )
        Switch(isOn, onCheckedChange = null, enabled = enabled, colors = colors)
    }
}
