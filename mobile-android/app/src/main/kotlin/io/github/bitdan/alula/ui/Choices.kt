package io.github.bitdan.alula.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.getValue
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import io.github.bitdan.alula.R
import io.github.bitdan.alula.platform.OwnerCheck
import io.github.bitdan.alula.platform.checkOwner
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.Effort
import io.github.bitdan.alula.protocol.Model
import io.github.bitdan.alula.protocol.PermissionMode
import io.github.bitdan.alula.sync.matches
import io.github.bitdan.alula.sync.mayUse

// Lists to choose from, for a session that exists and for one that is about to start.

/** Longer lists can be searched. */
const val SEARCHED_FROM = 9

@Composable
fun ModeChoices(modes: List<PermissionMode>, current: String?, access: Access, enabled: Boolean, onChoose: (PermissionMode) -> Unit) {
    if (modes.isEmpty()) return Hint(stringResource(R.string.no_modes))
    Group(stringResource(R.string.mode)) {
        GroupRows(modes) { mode ->
            val isAllowed = mayUse(mode, access)
            val note = if (mode.fullAuto && !isAllowed) R.string.full_auto_needs_access else noteOf(mode)
            GroupRow(
                mode.name,
                note = note?.let { stringResource(it) },
                isChosen = mode.id == current,
                enabled = enabled && isAllowed,
                icon = R.drawable.ic_full_auto.takeIf { mode.fullAuto },
                isWarning = mode.fullAuto,
            ) { onChoose(mode) }
        }
    }
}

@StringRes
private fun noteOf(mode: PermissionMode): Int? = when (mode.id) {
    "default" -> R.string.mode_default
    "plan" -> R.string.mode_plan
    "acceptEdits", "accept-edits" -> R.string.mode_accept_edits
    "bypassPermissions", "full-access" -> R.string.mode_full_auto
    "read-only" -> R.string.mode_read_only
    "auto" -> R.string.mode_auto
    "config" -> R.string.mode_config
    else -> if (mode.fullAuto) R.string.mode_full_auto else null
}

@Composable
fun ModelChoices(models: List<Model>, current: String?, enabled: Boolean, onChoose: (Model) -> Unit) {
    if (models.isEmpty()) return Hint(stringResource(R.string.models_loading))
    val query = rememberTextFieldState()
    if (models.size >= SEARCHED_FROM) SearchBox(query)
    val found = models.filter { matches(query.text.toString(), it.name, it.id) }
    if (found.isEmpty()) return Hint(stringResource(R.string.nothing_found))
    Group { GroupRows(found) { GroupRow(it.name, note = it.detail, isChosen = it.id == current, enabled = enabled) { onChoose(it) } } }
}

@Composable
fun EffortChoices(efforts: List<Effort>, current: String?, enabled: Boolean, onChoose: (Effort) -> Unit) = Group {
    GroupRows(efforts) { GroupRow(it.name, isChosen = it.id == current, enabled = enabled) { onChoose(it) } }
}

/** Whoever holds the phone may not be its owner, so full auto needs a fingerprint, a face or the screen lock. */
@Composable
fun rememberFullAutoCheck(notice: (Int) -> Unit): suspend () -> Boolean {
    val context = LocalContext.current
    val resources = LocalResources.current
    val tell by rememberUpdatedState(notice)
    return remember(context, resources) {
        {
            val result = checkOwner(context, resources.getString(R.string.full_auto_confirm), resources.getString(R.string.full_auto_confirm_hint))
            if (result == OwnerCheck.NoScreenLock) tell(R.string.full_auto_no_lock)
            result == OwnerCheck.Confirmed
        }
    }
}
