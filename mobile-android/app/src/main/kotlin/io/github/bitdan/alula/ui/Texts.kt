package io.github.bitdan.alula.ui

import android.content.res.Resources
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.connection.ProbeOutcome
import io.github.bitdan.alula.connection.ProbeResult
import io.github.bitdan.alula.protocol.CardContent
import io.github.bitdan.alula.protocol.ChangeKind
import io.github.bitdan.alula.protocol.CheckState
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.Opinion
import io.github.bitdan.alula.protocol.PairingLinkError
import io.github.bitdan.alula.protocol.PullState
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.protocol.StepState
import io.github.bitdan.alula.protocol.Stop
import io.github.bitdan.alula.protocol.StopReason
import io.github.bitdan.alula.protocol.TaskState
import io.github.bitdan.alula.protocol.Tokens
import io.github.bitdan.alula.protocol.Unseen
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.AddressProblem
import io.github.bitdan.alula.sync.AddressSource
import io.github.bitdan.alula.sync.Ago
import io.github.bitdan.alula.sync.KnownAddress
import io.github.bitdan.alula.sync.LocalSession
import io.github.bitdan.alula.sync.OutgoingMessage
import io.github.bitdan.alula.sync.SendFailure
import io.github.bitdan.alula.sync.SendState
import io.github.bitdan.alula.sync.Verdict
import io.github.bitdan.alula.sync.formatCount
import io.github.bitdan.alula.sync.timeAgo
import java.text.DateFormat
import java.util.Date

// Which words stand for what.

@StringRes
fun describe(status: LinkStatus): Int = when (status) {
    LinkStatus.Connecting -> R.string.status_connecting
    LinkStatus.Online -> R.string.status_online
    LinkStatus.Reconnecting -> R.string.status_reconnecting
    LinkStatus.NoNetwork -> R.string.status_no_network
    LinkStatus.Unreachable -> R.string.status_unreachable
    LinkStatus.Quit -> R.string.status_quit
    LinkStatus.Disabled -> R.string.status_disabled
    LinkStatus.Replaced -> R.string.status_replaced
    LinkStatus.UpdateApp -> R.string.status_update_app
    LinkStatus.UpdateComputer -> R.string.status_update_computer
    LinkStatus.Revoked -> R.string.status_revoked
}

@StringRes
fun describe(error: PairingLinkError): Int = when (error) {
    PairingLinkError.NotALink -> R.string.link_not_a_link
    PairingLinkError.OlderVersion -> R.string.status_update_computer
    PairingLinkError.NewerVersion -> R.string.link_newer_version
    PairingLinkError.Damaged -> R.string.link_damaged
}

@StringRes
private fun describe(code: ErrorCode): Int = when (code) {
    ErrorCode.BadRequest -> R.string.error_bad_request
    ErrorCode.UnknownOp, ErrorCode.UnsupportedVersion -> R.string.error_unknown_op
    ErrorCode.NotPaired -> R.string.error_not_paired
    ErrorCode.Forbidden -> R.string.error_forbidden
    ErrorCode.NotFound -> R.string.missing
    ErrorCode.NotPossible, ErrorCode.AlreadyHandled, ErrorCode.BackgroundRunning -> R.string.error_not_possible
    ErrorCode.NeedsComputer -> R.string.error_needs_computer
    ErrorCode.ImageMissing -> R.string.error_image_missing
    ErrorCode.PairFailed, ErrorCode.Failed -> R.string.error_failed
}

/** Null when there is nothing to say. */
@StringRes
fun describe(result: ActionResult): Int? = when (result) {
    ActionResult.Done -> null
    ActionResult.Offline -> R.string.error_offline
    ActionResult.Lost -> R.string.error_lost
    is ActionResult.Refused -> describe(result.code)
    is ActionResult.Stopped -> R.string.stop_other
}

/** The same in full, with what the computer said about it. */
fun describe(result: ActionResult, resources: Resources, @StringRes whenMissing: Int = R.string.missing): String = when {
    result is ActionResult.Stopped -> listOfNotNull(describe(result.stop, resources), result.stop.detail?.ifEmpty { null }).joinToString("\n\n")
    result == ActionResult.Refused(ErrorCode.NotFound) -> resources.getString(whenMissing)
    else -> describe(result)?.let(resources::getString).orEmpty()
}

/** What happened, how far it got, and what to do next. */
fun describe(stop: Stop, resources: Resources): String {
    val name = stop.name.orEmpty()
    return when (stop.why) {
        StopReason.NoRepo -> resources.getString(R.string.stop_no_repo)
        StopReason.Detached -> resources.getString(R.string.stop_detached)
        StopReason.OnDefault -> resources.getString(R.string.stop_on_default, name)
        StopReason.Nothing -> stop.count?.takeIf { it > 0 }?.let { resources.getString(R.string.stop_nothing_committed, name, it) } ?: resources.getString(R.string.stop_nothing, name)
        StopReason.Exists -> resources.getString(R.string.stop_exists)
        StopReason.NoRemote -> resources.getString(R.string.stop_no_remote)
        StopReason.NotGitHub -> resources.getString(R.string.stop_not_github, name)
        StopReason.BadBase -> resources.getString(R.string.stop_bad_base, name)
        StopReason.NoTitle -> resources.getString(R.string.stop_no_title)
        StopReason.Changed -> resources.getString(R.string.stop_changed)
        StopReason.Push -> resources.getString(R.string.stop_push)
        StopReason.Create -> resources.getString(R.string.stop_create)
        StopReason.Write -> resources.getString(R.string.stop_write)
        StopReason.Git -> resources.getString(R.string.stop_git)
        StopReason.GhMissing -> resources.getString(R.string.stop_gh_missing)
        StopReason.GhSignIn -> resources.getString(R.string.stop_gh_sign_in)
        StopReason.GhTimeout -> resources.getString(R.string.stop_gh_timeout)
        StopReason.GhNotFound -> resources.getString(R.string.stop_gh_not_found)
        StopReason.Gh -> resources.getString(R.string.stop_gh)
        StopReason.Elsewhere -> resources.getString(R.string.stop_elsewhere)
        StopReason.Locked -> resources.getString(R.string.stop_locked)
        StopReason.Main -> resources.getString(R.string.stop_main)
        StopReason.Open -> resources.getString(R.string.stop_open)
        StopReason.Busy -> resources.getString(R.string.stop_busy)
        StopReason.Trash -> resources.getString(R.string.stop_trash)
        StopReason.LeftRecord -> resources.getString(R.string.stop_left_record)
        StopReason.LeftBranch -> resources.getString(R.string.stop_left_branch)
        StopReason.NoGitHub -> resources.getString(R.string.stop_no_github)
        StopReason.IssuesOff -> resources.getString(R.string.stop_issues_off)
        StopReason.BadIssue -> resources.getString(R.string.stop_bad_issue)
        StopReason.OtherRepo -> resources.getString(R.string.stop_other_repo, name)
        StopReason.IsPull -> resources.getString(R.string.stop_is_pull, name)
        StopReason.BadBranch -> resources.getString(R.string.stop_bad_branch, name)
        StopReason.Offline -> resources.getString(R.string.stop_offline)
        StopReason.Other -> resources.getString(R.string.stop_other)
    }
}

@StringRes
fun describe(state: CheckState): Int = when (state) {
    CheckState.Failed -> R.string.check_failed
    CheckState.Running -> R.string.check_running
    CheckState.Cancelled -> R.string.check_cancelled
    CheckState.Passed -> R.string.check_passed
    CheckState.Skipped -> R.string.check_skipped
}

@StringRes
fun describe(opinion: Opinion): Int = when (opinion) {
    Opinion.Approved -> R.string.opinion_approved
    Opinion.Changes -> R.string.opinion_changes
    Opinion.Comment -> R.string.opinion_comment
}

@StringRes
private fun describe(failure: SendFailure): Int = when (failure) {
    is SendFailure.Refused -> describe(failure.code)
    SendFailure.SessionGone -> R.string.missing
    SendFailure.TooLong -> R.string.error_too_long
    SendFailure.ImageRefused -> R.string.error_image_refused
    SendFailure.Storage -> R.string.error_outbox_storage
    SendFailure.ImageLost -> R.string.error_image_lost
}

/** Whether a message arrived, and why not. */
@Composable
fun describe(message: OutgoingMessage, isOnline: Boolean): String {
    val state = when (message.state) {
        SendState.Waiting -> if (isOnline) R.string.message_sending else R.string.message_waiting
        SendState.Sent -> R.string.message_sending
        SendState.Delivered -> R.string.message_delivered
        SendState.Failed -> R.string.message_not_sent
        SendState.Unsure -> R.string.message_unsure
    }
    val why = if (message.state == SendState.Unsure) R.string.unsure_hint else message.failure?.let(::describe)
    return listOfNotNull(state, why).map { stringResource(it) }.joinToString(" · ")
}

@StringRes
fun describe(change: ChangeKind): Int = when (change) {
    ChangeKind.Add -> R.string.change_add
    ChangeKind.Update -> R.string.change_update
    ChangeKind.Delete -> R.string.change_delete
}

/** Why a file or a diff can not be read here. */
@StringRes
fun describe(unseen: Unseen): Int = when (unseen) {
    Unseen.Binary -> R.string.unseen_binary
    Unseen.Large -> R.string.unseen_large
    Unseen.Unknown -> R.string.unseen_unknown
    Unseen.Other -> R.string.unseen_other
}

@StringRes
fun describe(state: StepState): Int = when (state) {
    StepState.Done -> R.string.step_done
    StepState.Active -> R.string.step_active
    StepState.Pending -> R.string.step_pending
}

@StringRes
fun describe(state: TaskState): Int = when (state) {
    TaskState.Running -> R.string.task_running
    TaskState.Done -> R.string.task_done
    TaskState.Failed -> R.string.task_failed
    TaskState.Stopped -> R.string.task_stopped
    TaskState.Interrupted -> R.string.task_interrupted
    TaskState.Unknown -> R.string.task_unknown
}

/** Without a [state] while the computer has not found out. */
@StringRes
fun describe(state: PullState?): Int = when (state) {
    PullState.Open -> R.string.pull_open
    PullState.Draft -> R.string.pull_draft
    PullState.Merged -> R.string.pull_merged
    PullState.Closed -> R.string.pull_closed
    null -> R.string.pull_unknown
}

@StringRes
fun titleOf(card: CardContent): Int = when (card) {
    is CardContent.Command -> R.string.card_command
    is CardContent.Files -> R.string.card_files
    is CardContent.Permissions -> R.string.card_permissions
    is CardContent.Tool -> R.string.card_tool
    is CardContent.Delegation -> R.string.card_delegation
    is CardContent.Setup -> R.string.card_setup
    is CardContent.Plan -> R.string.plan
    is CardContent.Questions -> R.string.card_question
    is CardContent.Computer -> R.string.card_computer
}

/** Which way an address leads, and what is special about it. */
@Composable
fun describe(known: KnownAddress, isInUse: Boolean): String {
    val kind = if (known.isTailscale) "Tailscale" else stringResource(R.string.address_lan)
    val origin = if (known.source == AddressSource.User) stringResource(R.string.address_by_hand, kind) else kind
    return if (isInUse) stringResource(R.string.address_in_use, origin) else origin
}

@StringRes
fun describe(verdict: Verdict, status: LinkStatus): Int = when (verdict) {
    Verdict.Checking -> R.string.verdict_checking
    Verdict.Connected -> R.string.verdict_connected
    Verdict.Works -> R.string.verdict_works
    Verdict.TurnedDown -> describe(status)
    Verdict.NoNetwork -> R.string.verdict_no_network
    Verdict.Refused -> R.string.verdict_refused
    Verdict.Dropped -> R.string.verdict_dropped
    Verdict.Stranger -> R.string.verdict_stranger
    Verdict.Silent -> R.string.verdict_silent
}

@Composable
fun describe(result: ProbeResult): String = when (result.outcome) {
    ProbeOutcome.Works -> stringResource(R.string.probe_works, result.took)
    ProbeOutcome.Silent -> stringResource(R.string.probe_silent)
    ProbeOutcome.Refused -> stringResource(R.string.probe_refused)
    ProbeOutcome.Dropped -> stringResource(R.string.probe_dropped)
    ProbeOutcome.Stranger -> stringResource(R.string.probe_stranger)
    ProbeOutcome.NoNetwork -> stringResource(R.string.probe_no_network)
}

/** What to do next. Null when there is nothing to do about this address. */
@Composable
fun adviceFor(outcome: ProbeOutcome, known: KnownAddress, isLast: Boolean): String? {
    val port = known.address.substringAfterLast(':')
    return when (outcome) {
        ProbeOutcome.Works, ProbeOutcome.NoNetwork -> null
        ProbeOutcome.Silent -> {
            val range = if (known.address.startsWith("[")) "fd7a:115c:a1e0::/48" else "100.64.0.0/10"
            if (known.isTailscale) stringResource(R.string.advice_silent_tailscale, range) else stringResource(R.string.advice_silent_lan)
        }
        ProbeOutcome.Refused -> stringResource(R.string.advice_refused, port)
        ProbeOutcome.Dropped -> if (known.isTailscale) stringResource(R.string.advice_dropped_tailscale, port) else stringResource(R.string.advice_dropped_lan)
        ProbeOutcome.Stranger -> stringResource(if (isLast) R.string.advice_stranger_last else R.string.advice_stranger)
    }
}

@StringRes
fun describe(problem: AddressProblem): Int = when (problem) {
    AddressProblem.Invalid -> R.string.address_invalid
    AddressProblem.TooMany -> R.string.address_too_many
}

/** What a session is doing, or when it last did something. */
fun describe(local: LocalSession, now: Long, resources: Resources): String = when {
    local.isGone -> resources.getString(R.string.gone)
    else -> when (local.session.state) {
        SessionState.Asking -> resources.getString(R.string.waiting_for_you)
        SessionState.Failed -> resources.getString(R.string.state_failed)
        SessionState.Preparing -> resources.getString(R.string.state_preparing)
        SessionState.Running -> resources.getString(R.string.state_running)
        SessionState.Done -> resources.getString(R.string.state_done)
        SessionState.Idle -> if (local.session.unread) resources.getString(R.string.unread) else agoText(local.session.touched, now, resources)
    }
}

/** Empty when [time] is not known. */
fun agoText(time: Long, now: Long, resources: Resources): String = when (val ago = timeAgo(time, now)) {
    Ago.Unknown -> ""
    Ago.Now -> resources.getString(R.string.ago_now)
    is Ago.Minutes -> resources.getString(R.string.ago_minutes, ago.count)
    is Ago.Hours -> resources.getString(R.string.ago_hours, ago.count)
    is Ago.Days -> resources.getString(R.string.ago_days, ago.count)
    Ago.Earlier -> DateFormat.getDateInstance(DateFormat.SHORT).format(Date(time))
}

@Composable
fun tookText(seconds: Long): String =
    if (seconds < 60) stringResource(R.string.took_seconds, seconds) else stringResource(R.string.took_minutes, seconds / 60, seconds % 60)

/** How long something has been running, or ran. */
@Composable
fun elapsedText(seconds: Long): String = when {
    seconds < 60 -> stringResource(R.string.elapsed_seconds, seconds)
    seconds < 3600 -> stringResource(R.string.elapsed_minutes, seconds / 60, seconds % 60)
    else -> stringResource(R.string.elapsed_hours, seconds / 3600, seconds % 3600 / 60)
}

@Composable
fun tokensText(tokens: Tokens): String = stringResource(R.string.tokens, formatCount(tokens.input), formatCount(tokens.output))

/** An agent this version does not know keeps the name the computer uses. */
fun agentName(agent: String): String = when (agent) {
    "claude" -> "Claude"
    "codex" -> "Codex"
    "antigravity" -> "Antigravity"
    else -> agent
}
