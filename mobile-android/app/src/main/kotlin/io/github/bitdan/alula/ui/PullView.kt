package io.github.bitdan.alula.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.safeDrawingPadding
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.input.TextFieldLineLimits
import androidx.compose.foundation.text.input.TextFieldState
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.foundation.text.input.setTextAndPlaceCursorAtEnd
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.verticalScroll
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalResources
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.compose.ui.window.Dialog
import androidx.compose.ui.window.DialogProperties
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.Check
import io.github.bitdan.alula.protocol.CheckState
import io.github.bitdan.alula.protocol.HandOver
import io.github.bitdan.alula.protocol.HandOverKind
import io.github.bitdan.alula.protocol.Opinion
import io.github.bitdan.alula.protocol.PullDetail
import io.github.bitdan.alula.protocol.PullReady
import io.github.bitdan.alula.protocol.PullRequest
import io.github.bitdan.alula.protocol.PullWords
import io.github.bitdan.alula.protocol.Review
import io.github.bitdan.alula.protocol.StopReason
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.PullOrder
import io.github.bitdan.alula.sync.hasFailed
import io.github.bitdan.alula.sync.hasWishes
import io.github.bitdan.alula.sync.siteOf
import io.github.bitdan.alula.sync.splitIntoChunks
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

// Opening a pull request, and what others say about it. Their words are never read as Markdown.

/** What happened to the last try. [again]: only a new look helps. */
private data class Problem(val text: String, val needsLook: Boolean, val pull: PullRequest? = null)

/** From what would be pushed, over what to write, to the question before it leaves the computer. [onShow] gets the address of the pull request. */
@Composable
fun OpenPullView(computer: Computer, sessionKey: String, onClose: () -> Unit, onShow: (String) -> Unit) {
    val logic = LocalLogic.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val isOnline by computer.state.watch { it.status == LinkStatus.Online }
    var looks by remember { mutableIntStateOf(0) }
    var ready by remember { mutableStateOf<PullReady?>(null) }
    var problem by remember { mutableStateOf<Problem?>(null) }
    var isWriting by remember { mutableStateOf(false) }
    var isCreating by remember { mutableStateOf(false) }
    var isAsking by remember { mutableStateOf(false) }
    var written by remember { mutableStateOf<PullWords?>(null) }
    val title = rememberTextFieldState()
    val body = rememberTextFieldState()
    val base = rememberTextFieldState()
    var isDraft by rememberSaveable { mutableStateOf(false) }

    fun problemOf(result: ActionResult): Problem {
        val stop = (result as? ActionResult.Stopped)?.stop
        val text = if (result == ActionResult.Lost && isCreating) resources.getString(R.string.pull_lost) else describe(result, resources)
        val isUntouched = isCreating && stop != null && stop.why !in setOf(StopReason.Push, StopReason.Create, StopReason.Exists, StopReason.Other)
        return Problem(if (isUntouched) "${resources.getString(R.string.pull_nothing_pushed)}\n\n$text" else text, needsLook = result == ActionResult.Lost || stop?.why == StopReason.Changed, stop?.pull)
    }
    LaunchedEffect(looks, isOnline) {
        // What was filled in must not go away under the user's fingers only because the connection was.
        if (!isOnline || ready != null) return@LaunchedEffect
        problem = null
        when (val answer = logic.ask<Answer<PullReady>> { computer.preparePull(sessionKey, it) }) {
            is Answer.Got -> {
                val now = answer.value
                ready = now
                if (title.text.isEmpty()) title.setTextAndPlaceCursorAtEnd(now.title)
                if (body.text.isEmpty()) body.setTextAndPlaceCursorAtEnd(now.body)
                if (base.text.isEmpty()) base.setTextAndPlaceCursorAtEnd(now.base)
            }
            is Answer.Failed -> problem = problemOf(answer.result)
        }
    }
    val lookAgain = {
        ready = null
        problem = null
        looks += 1
    }
    val write = { seen: PullReady ->
        isWriting = true
        written = null
        problem = null
        val before = title.text.toString() to body.text.toString()
        scope.launch {
            when (val answer = logic.ask<Answer<PullWords>> { computer.writePull(sessionKey, seen.mark, it) }) {
                is Answer.Failed -> problem = problemOf(answer.result)
                is Answer.Got ->
                    if (before == title.text.toString() to body.text.toString()) use(answer.value, title, body) else written = answer.value
            }
            isWriting = false
        }
        Unit
    }
    val create = { seen: PullReady ->
        isCreating = true
        problem = null
        scope.launch {
            val order = PullOrder(seen.mark, title.text.toString().trim(), body.text.toString(), base.text.toString().trim(), isDraft)
            when (val answer = logic.ask<Answer<PullRequest>> { computer.createPull(sessionKey, order, it) }) {
                is Answer.Got -> onShow(answer.value.url)
                is Answer.Failed -> problem = problemOf(answer.result)
            }
            isCreating = false
        }
        Unit
    }

    Dialog({ if (!isCreating) onClose() }, DialogProperties(usePlatformDefaultWidth = false, decorFitsSystemWindows = false)) {
        Surface(Modifier.fillMaxSize(), color = palette.background, contentColor = palette.text) {
            Column(Modifier.safeDrawingPadding().imePadding()) {
                PageHeader(stringResource(R.string.open_pull), "", null) { if (!isCreating) onClose() }
                Column(Modifier.fillMaxSize().verticalScroll(rememberScrollState()).padding(16.dp), Arrangement.spacedBy(14.dp)) {
                    val seen = ready
                    if (seen == null && problem == null) Progressing(if (isOnline) R.string.pull_looking else R.string.error_offline)
                    if (seen != null) {
                        About(seen)
                        val enabled = !isCreating
                        Labelled(R.string.pull_title) { Boxed(title, R.string.pull_title, TextFieldLineLimits.MultiLine(maxHeightInLines = 4), enabled) }
                        Labelled(R.string.pull_body) { Boxed(body, R.string.pull_body, TextFieldLineLimits.MultiLine(minHeightInLines = 5, maxHeightInLines = 14), enabled) }
                        if (isWriting) Progressing(R.string.pull_writing) else SideButton(stringResource(R.string.pull_write), enabled = enabled && isOnline) { write(seen) }
                        written?.let { words ->
                            Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
                                Small(stringResource(R.string.pull_written))
                                Text(words.title, fontSize = 15.sp, lineHeight = 21.sp, fontWeight = FontWeight.SemiBold)
                                Text(words.body, fontSize = 14.sp, lineHeight = 20.sp)
                                SideButton(stringResource(R.string.pull_use_written), enabled = enabled) {
                                    use(words, title, body)
                                    written = null
                                }
                            }
                        }
                        Labelled(R.string.pull_base) { Boxed(base, R.string.pull_base, TextFieldLineLimits.SingleLine, enabled) }
                        SwitchRow(stringResource(R.string.pull_as_draft), isDraft, enabled = enabled) { isDraft = it }
                    }
                    problem?.let { shown ->
                        Failure(shown.text)
                        if (shown.pull != null) MainButton(stringResource(R.string.pull_show)) { onShow(shown.pull.url) }
                        else if (seen == null || shown.needsLook) SideButton(stringResource(R.string.look_again), enabled = isOnline, onClick = lookAgain)
                    }
                    if (seen != null && problem?.needsLook != true && problem?.pull == null) {
                        if (isCreating) Progressing(R.string.pull_creating)
                        else MainButton(stringResource(R.string.pull_next), Modifier.fillMaxWidth(), enabled = isOnline && !isWriting && title.text.isNotBlank() && base.text.isNotBlank()) { isAsking = true }
                    }
                }
            }
        }
        ready?.takeIf { isAsking }?.let { seen ->
            ConfirmPull(seen, title.text.toString().trim(), base.text.toString().trim(), isDraft, onClose = { isAsking = false }) { create(seen) }
        }
    }
}

private fun use(words: PullWords, title: TextFieldState, body: TextFieldState) {
    title.setTextAndPlaceCursorAtEnd(words.title)
    body.setTextAndPlaceCursorAtEnd(words.body)
}

/** What leaves the computer, where to, and what stays behind. */
@Composable
private fun About(seen: PullReady) = Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
    Text(stringResource(R.string.pull_pushes, seen.branch, seen.remote, seen.repo), fontSize = 15.sp, lineHeight = 22.sp)
    if (seen.dirty > 0) Warning(stringResource(R.string.pull_dirty, seen.dirty))
    if (seen.commits.isNotEmpty()) {
        val total = seen.total ?: seen.commits.size.toLong()
        Small(stringResource(R.string.pull_commits, total))
        for (commit in seen.commits) Text("· $commit", fontSize = 14.sp, lineHeight = 20.sp)
        if (total > seen.commits.size) Small(stringResource(R.string.more_progress))
    }
}

@Composable
private fun ConfirmPull(seen: PullReady, title: String, base: String, isDraft: Boolean, onClose: () -> Unit, onConfirm: () -> Unit) = AlertDialog(
    onDismissRequest = onClose,
    confirmButton = {
        PlainButton(stringResource(R.string.pull_push_and_open)) {
            onClose()
            onConfirm()
        }
    },
    dismissButton = { PlainButton(stringResource(R.string.cancel), onClick = onClose) },
    title = { Text(stringResource(if (isDraft) R.string.pull_confirm_draft else R.string.pull_confirm)) },
    text = {
        Column(Modifier.verticalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
            Text(title, fontWeight = FontWeight.SemiBold)
            Text(stringResource(R.string.pull_pushes, seen.branch, seen.remote, seen.repo))
            Text(stringResource(R.string.pull_goes_to, base))
            seen.total?.let { Text(stringResource(R.string.pull_commits, it)) }
            if (seen.dirty > 0) Warning(stringResource(R.string.pull_dirty, seen.dirty))
            Text(stringResource(R.string.pull_seen_by_others), color = palette.muted)
        }
    },
    containerColor = palette.surface,
)

@Composable
private fun Labelled(label: Int, content: @Composable () -> Unit) = Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
    Small(stringResource(label))
    content()
}

@Composable
private fun Boxed(state: TextFieldState, label: Int, limits: TextFieldLineLimits, enabled: Boolean) {
    val shape = RoundedCornerShape(10.dp)
    val frame = Modifier.fillMaxWidth().background(palette.card, shape).border(1.dp, palette.border, shape).heightIn(min = 48.dp).padding(12.dp)
    PlainField(state, stringResource(label), frame, limits = limits, enabled = enabled)
}

@Composable
fun Warning(text: String) = State(text, palette.warning)

/** Something takes its time. */
@Composable
fun Progressing(text: Int) = Text(stringResource(text), Modifier.semantics { liveRegion = LiveRegionMode.Polite }, color = palette.muted, fontSize = 15.sp, lineHeight = 22.sp)

@Composable
fun Failure(text: String) = SelectionContainer {
    Text(text, Modifier.semantics { liveRegion = LiveRegionMode.Assertive }, color = palette.danger, fontSize = 15.sp, lineHeight = 22.sp)
}

/** The checks and opinions of one pull request. Asked for again only while somebody looks at them, and no sooner than the computer says. */
@Composable
fun PullPage(computer: Computer, sessionKey: String, url: String, onHandOver: (String, HandOverKind) -> Unit) {
    val context = LocalContext.current
    val notice = rememberNotice()
    val loaded = rememberDetail(computer, sessionKey, url)
    val mayAct by computer.state.watch { it.access != Access.Read }
    var leavingFor by remember { mutableStateOf<String?>(null) }
    val known = loaded.value
    LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(bottom = 24.dp)) {
        if (loaded.isWaiting) item(key = "waiting") { Waiting(loaded) }
        if (known == null) {
            item(key = "browser") { SideButton(stringResource(R.string.open_in_browser), Modifier.padding(horizontal = 16.dp)) { openPull(context, url)?.let(notice) } }
            return@LazyColumn
        }
        item(key = "about") {
            PageRow {
                PullAbout(known.pull)
                PlainButton(stringResource(R.string.open_in_browser), color = palette.accent) { openPull(context, known.pull.url)?.let(notice) }
            }
        }
        item(key = "checks") {
            Part(R.string.checks) {
                if (known.checks.isEmpty()) Small(stringResource(R.string.no_checks))
                if (known.hasFailed && mayAct) SideButton(stringResource(R.string.hand_checks), enabled = loaded.isOnline) { onHandOver(known.mark, HandOverKind.Checks) }
            }
        }
        items(known.checks) { check -> CheckRow(check) { leavingFor = it } }
        if (known.moreChecks > 0) item(key = "more checks") { Small(stringResource(R.string.more_checks, known.moreChecks), Modifier.padding(horizontal = 16.dp, vertical = 10.dp)) }
        item(key = "reviews") {
            Part(R.string.reviews) {
                if (known.reviews.isEmpty()) Small(stringResource(R.string.no_reviews))
                if (known.hasWishes && mayAct) SideButton(stringResource(R.string.hand_reviews), enabled = loaded.isOnline) { onHandOver(known.mark, HandOverKind.Reviews) }
            }
        }
        items(known.reviews) { ReviewRow(it) }
        if (known.moreReviews > 0) item(key = "more reviews") { Small(stringResource(R.string.more_reviews, known.moreReviews), Modifier.padding(horizontal = 16.dp, vertical = 10.dp)) }
    }
    leavingFor?.let { address ->
        val site = siteOf(address)
        AlertDialog(
            onDismissRequest = { leavingFor = null },
            confirmButton = {
                if (site != null) {
                    PlainButton(stringResource(R.string.open_in_browser)) {
                        leavingFor = null
                        openPage(context, address)?.let(notice)
                    }
                }
            },
            dismissButton = { PlainButton(stringResource(R.string.cancel)) { leavingFor = null } },
            title = { Text(if (site == null) stringResource(R.string.not_a_page) else stringResource(R.string.leads_to, site)) },
            text = { Text(address) },
            containerColor = palette.surface,
        )
    }
}

@Composable
private fun rememberDetail(computer: Computer, sessionKey: String, url: String): Loaded<PullDetail> {
    val logic = LocalLogic.current
    val resources = LocalResources.current
    val lifecycle = LocalLifecycleOwner.current
    val isOnline by computer.state.watch { it.status == LinkStatus.Online }
    var tries by remember { mutableIntStateOf(0) }
    var value by remember { mutableStateOf<PullDetail?>(null) }
    var failure by remember { mutableStateOf<String?>(null) }
    LaunchedEffect(isOnline, tries) {
        lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) {
            while (true) {
                when (val answer = logic.ask<Answer<PullDetail>> { computer.getPullDetail(sessionKey, url, it) }) {
                    is Answer.Got -> {
                        value = answer.value
                        failure = null
                    }
                    is Answer.Failed -> {
                        failure = describe(answer.result, resources)
                        return@repeatOnLifecycle
                    }
                }
                delay(value?.again ?: break)
            }
        }
    }
    return Loaded(value, failure, isOnline, R.string.checks_loading) { tries += 1 }
}

@Composable
private fun Part(title: Int, content: @Composable () -> Unit) = Column(
    Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, top = 20.dp, bottom = 6.dp),
    Arrangement.spacedBy(8.dp),
) {
    Text(stringResource(title), Modifier.semantics { heading() }, fontSize = 17.sp, lineHeight = 22.sp, fontWeight = FontWeight.SemiBold)
    content()
}

@Composable
private fun colorOf(state: CheckState): Color = when (state) {
    CheckState.Failed -> palette.danger
    CheckState.Running -> palette.accent
    CheckState.Passed -> palette.ok
    CheckState.Cancelled, CheckState.Skipped -> palette.muted
}

@Composable
private fun CheckRow(check: Check, onOpen: (String) -> Unit) {
    val open = check.url?.let { url -> Modifier.clickable(onClickLabel = stringResource(R.string.open_in_browser), role = Role.Button) { onOpen(url) } } ?: Modifier
    PageRow(open.semantics(mergeDescendants = true) {}) {
        Title(check.name)
        State(stringResource(describe(check.state)), colorOf(check.state))
    }
}

@Composable
private fun ReviewRow(review: Review) = PageRow {
    val verdict = review.verdict?.let { stringResource(describe(it)) }
    val who = listOfNotNull(review.author, review.role.takeIf { it.isNotEmpty() && it != "NONE" }).joinToString(" · ")
    Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
        State(who, palette.text)
        val color = when (review.verdict) {
            Opinion.Approved -> palette.ok
            Opinion.Changes -> palette.danger
            else -> palette.muted
        }
        if (verdict != null) State(verdict, color)
    }
    review.place?.let { Small(if (review.isOutdated) "$it · ${stringResource(R.string.review_outdated)}" else it) }
    if (review.text.isNotEmpty()) SelectionContainer { Text(review.text, fontSize = 15.sp, lineHeight = 22.sp) }
    if (review.isCut) Small(stringResource(R.string.review_cut))
    if (!review.asks && review.text.isNotEmpty()) Small(stringResource(R.string.review_not_handed))
}

/** The whole message first, then the button that sends it. */
@Composable
fun HandOverPage(computer: Computer, sessionKey: String, mark: String, what: HandOverKind, onBack: () -> Unit) {
    val logic = LocalLogic.current
    val resources = LocalResources.current
    val scope = rememberCoroutineScope()
    val loaded = rememberLoaded<HandOver>(computer, whenMissing = R.string.missing, loading = R.string.hand_preparing) { prepareHandOver(sessionKey, mark, what, it) }
    var isSending by remember { mutableStateOf(false) }
    var isSent by remember { mutableStateOf(false) }
    var failure by remember { mutableStateOf<String?>(null) }
    val known = loaded.value
    val chunks = remember(known) { splitIntoChunks(known?.text.orEmpty()) }
    Column(Modifier.fillMaxSize()) {
        if (known == null) {
            Waiting(loaded)
            return@Column
        }
        SelectionContainer(Modifier.weight(1f)) {
            LazyColumn(Modifier.fillMaxSize(), contentPadding = PaddingValues(16.dp)) { items(chunks) { Text(it, style = CodeStyle) } }
        }
        HorizontalDivider(color = palette.border)
        Column(Modifier.fillMaxWidth().padding(16.dp), Arrangement.spacedBy(8.dp)) {
            failure?.let { Failure(it) }
            when {
                isSent -> {
                    Text(stringResource(R.string.hand_sent), Modifier.semantics { liveRegion = LiveRegionMode.Polite }, fontSize = 15.sp, lineHeight = 22.sp)
                    SideButton(stringResource(R.string.back), onClick = onBack)
                }
                isSending -> Progressing(R.string.message_sending)
                else -> {
                    if (failure == null) Small(stringResource(R.string.hand_hint))
                    MainButton(stringResource(R.string.hand_send), Modifier.fillMaxWidth(), enabled = loaded.isOnline) {
                        isSending = true
                        failure = null
                        scope.launch {
                            val result = logic.ask<ActionResult> { computer.sendHandOver(sessionKey, known.hand, it) }
                            isSending = false
                            if (result == ActionResult.Done) isSent = true else failure = describe(result, resources, R.string.hand_gone)
                        }
                    }
                }
            }
        }
    }
}
