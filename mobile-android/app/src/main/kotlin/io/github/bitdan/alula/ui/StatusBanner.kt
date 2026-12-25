package io.github.bitdan.alula.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.sync.Computer

/** Says why the computer is not connected. Nothing at all while it is. */
@Composable
fun StatusBanner(computer: Computer, onDiagnose: () -> Unit) {
    val logic = LocalLogic.current
    val status by computer.state.watch { it.status }
    if (status == LinkStatus.Online) return
    val canRetry = status != LinkStatus.Connecting && status != LinkStatus.Reconnecting && status != LinkStatus.Revoked
    // Where the way to the computer may be the problem. The others already say what is wrong.
    val canDiagnose = canRetry && status != LinkStatus.Replaced && status != LinkStatus.UpdateApp && status != LinkStatus.UpdateComputer
    Column(Modifier.fillMaxWidth().background(palette.card).semantics { liveRegion = LiveRegionMode.Polite }) {
        // The buttons go below what is too long to stand next to them.
        FlowRow(Modifier.fillMaxWidth().heightIn(min = 40.dp).padding(start = 14.dp), itemVerticalAlignment = Alignment.CenterVertically) {
            Text(
                stringResource(describe(status)),
                Modifier.padding(top = 6.dp, bottom = 6.dp, end = 14.dp),
                color = if (canRetry) palette.text else palette.muted,
                fontSize = 13.sp,
                lineHeight = 18.sp,
            )
            if (canRetry) {
                Row(Modifier.weight(1f), Arrangement.End) {
                    if (canDiagnose) PlainButton(stringResource(R.string.diagnose), onClick = onDiagnose)
                    PlainButton(stringResource(R.string.retry)) { logic.post(computer::retryNow) }
                }
            }
        }
        HorizontalDivider(color = palette.border)
    }
}
