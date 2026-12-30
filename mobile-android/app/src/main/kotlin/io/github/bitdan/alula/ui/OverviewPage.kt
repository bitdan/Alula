package io.github.bitdan.alula.ui

import android.content.res.Resources
import android.text.format.Formatter
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.itemsIndexed
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.Quota
import io.github.bitdan.alula.protocol.QuotaWindow
import io.github.bitdan.alula.protocol.TransferContent
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.LocalSession
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.PairedState
import io.github.bitdan.alula.sync.Progress
import io.github.bitdan.alula.sync.TransferRecord
import io.github.bitdan.alula.sync.needsUser
import io.github.bitdan.alula.sync.overviewOf
import io.github.bitdan.alula.sync.placedAt
import io.github.bitdan.alula.sync.progressOf
import io.github.bitdan.alula.sync.safeFileName
import kotlinx.coroutines.delay

/** The computer says nothing when this changes. */
private const val ASK_QUOTA_EVERY = 60_000L

/** How many sessions wait for the user, on all computers. */
@Composable
fun waitingOn(state: PairedState): Int =
    fromEach(state.computers) { computer -> computer.sessions.count { !it.isGone && it.session.needsUser } }.sumOf { it.second }

/** What happens on all computers. Everything comes from what the sessions say already, except for the quota. */
@Composable
fun OverviewPage(state: PairedState, selected: PairedComputer, showsStatus: Boolean, ways: ChatWays) {
    val now = rememberNow()
    val several = state.computers.size > 1
    val overviews = fromEach(state.computers) { it.sessions }.map { (paired, sessions) -> paired to overviewOf(sessions) }
    val statuses = fromEach(state.computers) { it.status }
    val moving = state.computers.flatMap { paired ->
        key(paired.id) {
            val records by paired.computer.transfers.state.watch { it.moving }
            records.map { paired to it }
        }
    }
    val waiting = overviews.flatMap { (paired, one) -> one.waiting.map { paired to it } }.sortedByDescending { it.second.session.placedAt }
    val running = overviews.flatMap { (paired, one) -> one.running.map { paired to it } }.sortedByDescending { it.second.session.placedAt }
    val finished = overviews.flatMap { (paired, one) -> one.finished.map { paired to it } }.sortedByDescending { it.second.session.placedAt }
    Column {
        ListHeader(stringResource(R.string.overview))
        if (showsStatus && statuses.none { it.second == LinkStatus.Online }) StatusBanner(selected.computer) { ways.onDiagnose(selected) }
        LazyColumn(Modifier.weight(1f), contentPadding = PaddingValues(start = 12.dp, end = 12.dp, bottom = 16.dp)) {
            if (waiting.isEmpty()) item(key = "calm") { Hint(stringResource(R.string.overview_calm), Modifier.padding(vertical = 6.dp)) }
            if (waiting.isNotEmpty()) item(key = "waiting") { Title(R.string.waiting_for_you, waiting.size) }
            items(waiting, { "${it.first.id}/${it.second.key}" }) { (paired, local) -> WaitingCard(paired, local, now, several, ways) }
            items(state.computers, { "schedule/${it.id}" }) { ScheduleEntry(it, ways) }
            val count = running.size + moving.size
            if (count > 0) item(key = "running") { Title(R.string.overview_running, count) }
            itemsIndexed(running, { _, it -> "${it.first.id}/${it.second.key}" }) { index, (paired, local) ->
                InGroup(index, count - 1) { SessionLine(paired, local, now, several, ways) }
            }
            itemsIndexed(moving, { _, it -> "file/${it.first.id}/${it.second.id}" }) { index, (paired, record) ->
                InGroup(running.size + index, count - 1) { FileLine(paired, record, ways) }
            }
            if (finished.isNotEmpty()) item(key = "finished") { Title(R.string.overview_finished) }
            itemsIndexed(finished, { _, it -> "${it.first.id}/${it.second.key}" }) { index, (paired, local) ->
                InGroup(index, finished.lastIndex) { SessionLine(paired, local, now, several, ways) }
            }
            item(key = "quota") { Title(R.string.overview_quota) }
            items(state.computers, { "quota/${it.id}" }) { QuotaCard(it, now, several) }
        }
    }
}

@Composable
private fun Title(@StringRes title: Int, count: Int? = null) = Row(Modifier.padding(start = 6.dp, top = 16.dp, bottom = 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
    Text(stringResource(title), Modifier.semantics { heading() }, fontSize = 15.sp, fontWeight = FontWeight.SemiBold)
    if (count != null) Text(count.toString(), color = palette.muted, fontSize = 13.sp)
}

/** One of several rows that look like one card. */
@Composable
private fun InGroup(index: Int, last: Int, content: @Composable () -> Unit) = Column(Modifier.clip(cardPart(index, last)).background(palette.surface)) {
    if (index > 0) GroupLine()
    content()
}

private fun placeOf(paired: PairedComputer, local: LocalSession, computer: String?): String =
    listOfNotNull(local.session.project?.name ?: local.session.folder, computer).joinToString(" · ")

/** With everything that has to be decided on, so that nobody has to open the session for it. */
@Composable
private fun WaitingCard(paired: PairedComputer, local: LocalSession, now: Long, several: Boolean, ways: ChatWays) {
    val session = local.session
    val isReader by paired.computer.state.watch { it.access == Access.Read }
    val place = placeOf(paired, local, if (several) nameOf(paired) else null)
    Column(Modifier.padding(bottom = 10.dp).clip(RoundedCornerShape(14.dp)).background(palette.surface)) {
        ChatRow(
            session.title,
            agoText(session.placedAt, now, LocalResources.current),
            "$place · ${agentName(session.agent)}",
            { AgentAvatar(session) },
            Modifier.clickable(role = Role.Button) { ways.onSession(paired, local.key) },
        )
        Column(Modifier.padding(start = 10.dp, end = 10.dp, bottom = 10.dp), Arrangement.spacedBy(8.dp)) {
            for (card in session.cards) CardView(paired.computer, local.key, card)
            if (isReader) Hint(stringResource(R.string.read_only))
        }
    }
}

@Composable
private fun SessionLine(paired: PairedComputer, local: LocalSession, now: Long, several: Boolean, ways: ChatWays) {
    val resources = LocalResources.current
    val place = placeOf(paired, local, if (several) nameOf(paired) else null)
    Column {
        ChatRow(
            local.session.title,
            agoText(local.session.placedAt, now, resources),
            lineOf(local, resources).let { if (it.isEmpty()) "$place · ${agentName(local.session.agent)}" else resources.getString(R.string.line_in, place, it) },
            { AgentAvatar(local.session) },
            Modifier.clickable(role = Role.Button) { ways.onSession(paired, local.key) },
            lineColor(local),
        )
        // The one that is being done is not done yet.
        (progressOf(local.session) as? Progress.Step)?.let { Bar((it.step - 1).toFloat() / it.steps) }
    }
}

@Composable
private fun FileLine(paired: PairedComputer, record: TransferRecord, ways: ChatWays) {
    val file = record.item.content as? TransferContent.File ?: return
    val size = Formatter.formatFileSize(LocalContext.current, file.size)
    val share = if (file.size > 0) record.item.have.toFloat() / file.size else 0f
    Column {
        ChatRow(
            safeFileName(file.name),
            "${(share * 100).toInt()}%",
            stringResource(if (record.item.isIncoming) R.string.file_from else R.string.file_to, nameOf(paired), size),
            { ComputerAvatar(paired) },
            Modifier.clickable(role = Role.Button) { ways.onComputer(paired) },
        )
        Bar(share)
    }
}

/** The words above it say the same. */
@Composable
private fun Bar(share: Float) =
    LinearProgressIndicator({ share }, Modifier.fillMaxWidth().padding(start = 63.dp, end = 12.dp, bottom = 12.dp).clearAndSetSemantics {}, trackColor = palette.border)

@Composable
private fun QuotaCard(paired: PairedComputer, now: Long, showsComputer: Boolean) {
    val logic = LocalLogic.current
    val lifecycle = LocalLifecycleOwner.current
    val isOnline by paired.computer.state.watch { it.status == LinkStatus.Online }
    var quotas by remember { mutableStateOf<List<Quota>?>(null) }
    LaunchedEffect(lifecycle, isOnline) {
        if (!isOnline) return@LaunchedEffect
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                val answer = logic.ask<Answer<List<Quota>>>(paired.computer::getQuotas)
                if (answer is Answer.Got) quotas = answer.value
                delay(ASK_QUOTA_EVERY)
            }
        }
    }
    val known = quotas
    val name = nameOf(paired)
    Column(Modifier.padding(bottom = 10.dp).fillMaxWidth().clip(RoundedCornerShape(14.dp)).background(palette.surface).padding(vertical = 6.dp)) {
        if (showsComputer) Hint(name, Modifier.padding(vertical = 4.dp))
        when {
            known == null -> Hint(stringResource(if (isOnline) R.string.loading_short else R.string.quota_offline), Modifier.padding(vertical = 8.dp))
            known.isEmpty() -> Hint(stringResource(R.string.quota_none), Modifier.padding(vertical = 8.dp))
            else -> for (quota in known) QuotaRow(quota, now)
        }
    }
}

@Composable
private fun QuotaRow(quota: Quota, now: Long) = Column(Modifier.padding(horizontal = 14.dp, vertical = 8.dp), Arrangement.spacedBy(6.dp)) {
    val resources = LocalResources.current
    // The one that ends first counts.
    val first = quota.windows.first()
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalAlignment = Alignment.CenterVertically) {
        Text(agentName(quota.agent), Modifier.weight(1f), fontSize = 16.sp, fontWeight = FontWeight.Medium)
        Text(describe(first, now, resources), color = if (first.left <= FEW) palette.danger else palette.muted, fontSize = 13.sp)
    }
    LinearProgressIndicator(
        { first.left / 100f },
        Modifier.fillMaxWidth().clearAndSetSemantics {},
        color = if (first.left <= FEW) palette.danger else palette.accent,
        trackColor = palette.border,
    )
    for (window in quota.windows.drop(1)) Small(describe(window, now, resources))
}

/** In percent. */
private const val FEW = 10

private fun describe(window: QuotaWindow, now: Long, resources: Resources): String {
    val left = resources.getString(R.string.quota_window, window.name, window.left)
    val minutes = ((window.resets ?: return left) - now) / 60_000
    val resets = when {
        minutes < 1 -> return left
        minutes < 60 -> resources.getString(R.string.resets_minutes, minutes)
        minutes < 48 * 60 -> resources.getString(R.string.resets_hours, minutes / 60)
        else -> resources.getString(R.string.resets_days, minutes / (24 * 60))
    }
    return "$left · $resets"
}
