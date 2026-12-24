package io.github.bitdan.alula.ui

import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.collectAsState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalConfiguration
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.BuildConfig
import io.github.bitdan.alula.R
import io.github.bitdan.alula.update.Release
import io.github.bitdan.alula.update.UpdateCheck
import io.github.bitdan.alula.update.UpdateProblem
import io.github.bitdan.alula.update.UpdateState
import io.github.bitdan.alula.update.UpdateStep
import io.github.bitdan.alula.update.Updater
import java.util.Locale

/** Null in builds of one's own: they are signed with another key and cannot take a release. */
val LocalUpdater = staticCompositionLocalOf<Updater?> { null }

/** The newer version, and how far getting it is. Nothing when there is none. [isBrief]: it lies above something else, and can be put off. */
@Composable
fun UpdateCard(updater: Updater, modifier: Modifier = Modifier, isBrief: Boolean = false) {
    val logic = LocalLogic.current
    val state by updater.state.collectAsState()
    val release = state.release ?: return
    if (isBrief && state.isHidden) return
    val step = state.step
    val problem = state.problem
    val isDownloading = step == UpdateStep.Downloading
    val notes = if (LocalConfiguration.current.locales[0].language == "zh") release.notesZh else release.notesEn
    val act = { action: Updater.() -> Unit -> logic.post { updater.action() } }
    Column(modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(palette.surface).padding(14.dp), Arrangement.spacedBy(8.dp)) {
        Text(stringResource(R.string.update_available, release.version), Modifier.semantics { heading() }, fontSize = 16.sp, fontWeight = FontWeight.SemiBold)
        if (notes.isNotEmpty()) {
            Text(notes, color = palette.muted, fontSize = 14.sp, lineHeight = 20.sp, maxLines = if (isBrief) 4 else Int.MAX_VALUE, overflow = TextOverflow.Ellipsis)
        }
        if (isDownloading) {
            val label = stringResource(R.string.update_downloading)
            LinearProgressIndicator(
                progress = { state.received.toFloat() / release.size },
                Modifier.fillMaxWidth().semantics { contentDescription = label },
                trackColor = palette.border,
            )
        }
        Text(
            describe(state, release),
            // Not read out while it counts up.
            if (isDownloading) Modifier else Modifier.semantics { liveRegion = LiveRegionMode.Polite },
            color = if (problem == null || problem == UpdateProblem.Cancelled) palette.text else palette.danger,
            fontSize = 14.sp,
            lineHeight = 20.sp,
        )
        FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
            when (step) {
                UpdateStep.Offered -> MainButton(stringResource(if (problem == null) R.string.update_download else R.string.retry)) { act { startDownload() } }
                UpdateStep.Downloading, UpdateStep.Checking -> SideButton(stringResource(R.string.cancel)) { act { cancelDownload() } }
                UpdateStep.Ready, UpdateStep.Installing -> MainButton(stringResource(R.string.update_install)) { act { install() } }
                UpdateStep.AskingToAllow -> MainButton(stringResource(R.string.update_allow)) { act { allow() } }
            }
            if (isBrief && step in listOf(UpdateStep.Offered, UpdateStep.Ready, UpdateStep.AskingToAllow)) {
                PlainButton(stringResource(R.string.update_later)) { act { hide() } }
            }
        }
    }
}

@Composable
private fun describe(state: UpdateState, release: Release): String {
    state.problem?.let { return stringResource(describe(it)) }
    return when (state.step) {
        UpdateStep.Offered -> stringResource(R.string.update_size, megabytes(release.size))
        UpdateStep.Downloading -> "${megabytes(state.received)} / ${megabytes(release.size)} MB"
        UpdateStep.Checking -> stringResource(R.string.update_verifying)
        UpdateStep.Ready -> stringResource(R.string.update_ready)
        UpdateStep.AskingToAllow -> stringResource(R.string.update_asking)
        UpdateStep.Installing -> stringResource(R.string.update_installing)
    }
}

@StringRes
private fun describe(problem: UpdateProblem): Int = when (problem) {
    UpdateProblem.Network -> R.string.update_problem_network
    UpdateProblem.Damaged -> R.string.update_problem_damaged
    UpdateProblem.NoSpace -> R.string.update_problem_space
    UpdateProblem.NotAllowed -> R.string.update_problem_not_allowed
    UpdateProblem.Cancelled -> R.string.update_problem_cancelled
    UpdateProblem.OtherSigner -> R.string.update_problem_signer
    UpdateProblem.Blocked -> R.string.update_problem_blocked
    UpdateProblem.Failed -> R.string.update_problem_failed
}

private fun megabytes(bytes: Long) = String.format(Locale.ROOT, "%.1f", bytes / 1_000_000.0)

@Composable
fun UpdateSettings() {
    val logic = LocalLogic.current
    val updater = LocalUpdater.current
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Group(stringResource(R.string.update)) {
            InfoRow(stringResource(R.string.update_installed), BuildConfig.VERSION_NAME)
            if (updater != null) {
                val check by updater.state.watch { it.check }
                GroupLine()
                PlainButton(stringResource(R.string.update_check), Modifier.fillMaxWidth(), enabled = check != UpdateCheck.Checking) { logic.post(updater::checkNow) }
            }
        }
        if (updater == null) return@Column Hint(stringResource(R.string.update_off))
        val check by updater.state.watch { it.check }
        val answer = when (check) {
            UpdateCheck.Idle -> null
            UpdateCheck.Checking -> R.string.update_checking
            UpdateCheck.Current -> R.string.update_current
            UpdateCheck.Failed -> R.string.update_failed
            UpdateCheck.Untrusted -> R.string.update_untrusted
        }
        if (answer != null) Hint(stringResource(answer), Modifier.semantics { liveRegion = LiveRegionMode.Polite })
        UpdateCard(updater)
    }
}
