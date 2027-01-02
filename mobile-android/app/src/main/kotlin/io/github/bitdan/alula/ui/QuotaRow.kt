package io.github.bitdan.alula.ui

import android.text.format.DateFormat
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.protocol.Quota
import java.time.Instant
import java.time.ZoneId
import java.time.format.DateTimeFormatter
import java.util.Locale

@Composable
internal fun QuotaRow(quota: Quota, now: Long) {
    val locale = LocalResources.current.configuration.locales[0]
    val use24Hours = DateFormat.is24HourFormat(LocalContext.current)
    Column(Modifier.padding(horizontal = 14.dp, vertical = 8.dp), Arrangement.spacedBy(6.dp)) {
        Text(agentName(quota.agent), fontSize = 16.sp, fontWeight = FontWeight.Medium)
        for (window in quota.windows) {
            val low = window.left <= 10
            val reset = quotaReset(window.resets, now, locale, use24Hours)
            Row(
                Modifier.fillMaxWidth().semantics(mergeDescendants = true) {},
                horizontalArrangement = Arrangement.spacedBy(8.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Text(window.name, Modifier.weight(1f), fontSize = 13.sp)
                LinearProgressIndicator(
                    { window.left / 100f },
                    Modifier.weight(2f).clearAndSetSemantics {},
                    color = if (low) palette.danger else palette.accent,
                    trackColor = palette.border,
                )
                Text("${window.left}%", color = if (low) palette.danger else palette.muted, fontSize = 13.sp)
                Text(
                    reset?.let { stringResource(R.string.quota_reset, it) }.orEmpty(),
                    Modifier.weight(2.6f), color = palette.muted, fontSize = 13.sp, textAlign = TextAlign.End,
                )
            }
        }
    }
}

internal fun quotaReset(resets: Long?, now: Long, locale: Locale, use24Hours: Boolean, zone: ZoneId = ZoneId.systemDefault()): String? {
    if (resets == null || resets <= now) return null
    val at = Instant.ofEpochMilli(resets).atZone(zone)
    val today = Instant.ofEpochMilli(now).atZone(zone).toLocalDate()
    val prefix = when {
        at.toLocalDate() == today -> ""
        at.toLocalDate() < today.plusWeeks(1) -> "EEE "
        else -> "MMM d "
    }
    val clock = if (use24Hours) "HH:mm" else "h:mm a"
    return at.format(DateTimeFormatter.ofPattern(prefix + clock, locale))
}
