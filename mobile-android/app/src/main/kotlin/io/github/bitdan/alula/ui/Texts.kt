package io.github.bitdan.alula.ui

import android.content.res.Resources
import androidx.annotation.StringRes
import androidx.compose.runtime.Composable
import androidx.compose.ui.res.stringResource
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.CardContent
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.PairingLinkError
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.protocol.Tokens
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.Ago
import io.github.bitdan.alula.sync.LocalSession
import io.github.bitdan.alula.sync.OutgoingMessage
import io.github.bitdan.alula.sync.SendFailure
import io.github.bitdan.alula.sync.SendState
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
    ErrorCode.NotPossible, ErrorCode.AlreadyHandled -> R.string.error_not_possible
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
}

@StringRes
private fun describe(failure: SendFailure): Int = when (failure) {
    is SendFailure.Refused -> describe(failure.code)
    SendFailure.SessionGone -> R.string.missing
    SendFailure.TooLong -> R.string.error_too_long
    SendFailure.ImageRefused -> R.string.error_image_refused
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

/** What a session is doing, or when it last did something. */
fun describe(local: LocalSession, now: Long, resources: Resources): String = when {
    local.isGone -> resources.getString(R.string.gone)
    else -> when (local.session.state) {
        SessionState.Asking -> resources.getString(R.string.waiting_for_you)
        SessionState.Failed -> resources.getString(R.string.state_failed)
        SessionState.Preparing -> resources.getString(R.string.state_preparing)
        SessionState.Running -> resources.getString(R.string.state_running)
        SessionState.Done -> resources.getString(R.string.state_done)
        SessionState.Idle -> when (val ago = timeAgo(local.session.touched, now)) {
            Ago.Unknown -> ""
            Ago.Now -> resources.getString(R.string.ago_now)
            is Ago.Minutes -> resources.getString(R.string.ago_minutes, ago.count)
            is Ago.Hours -> resources.getString(R.string.ago_hours, ago.count)
            is Ago.Days -> resources.getString(R.string.ago_days, ago.count)
            Ago.Earlier -> DateFormat.getDateInstance(DateFormat.SHORT).format(Date(local.session.touched))
        }
    }
}

@Composable
fun tookText(seconds: Long): String =
    if (seconds < 60) stringResource(R.string.took_seconds, seconds) else stringResource(R.string.took_minutes, seconds / 60, seconds % 60)

@Composable
fun tokensText(tokens: Tokens): String = stringResource(R.string.tokens, formatCount(tokens.input), formatCount(tokens.output))

/** An agent this version does not know keeps the name the computer uses. */
fun agentName(agent: String): String = when (agent) {
    "claude" -> "Claude"
    "codex" -> "Codex"
    "antigravity" -> "Antigravity"
    else -> agent
}
