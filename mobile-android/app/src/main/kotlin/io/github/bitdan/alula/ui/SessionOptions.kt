package io.github.bitdan.alula.ui

import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.layout.Column
import androidx.compose.material3.Switch
import androidx.compose.material3.SwitchDefaults
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.ModelOptions
import io.github.bitdan.alula.protocol.PermissionMode
import io.github.bitdan.alula.protocol.Session
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.Computer
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch

private enum class Page { Main, Agent, Model, Effort }

private val Agents = listOf("claude", "codex", "antigravity")

/** Agent, model, effort and permissions of a session. [onNewChat]: the history cannot go along, so start an empty one with this agent. */
@Composable
fun SessionOptions(
    computer: Computer,
    sessionKey: String,
    session: Session,
    isOnline: Boolean,
    onClose: () -> Unit,
    onOpen: (String) -> Unit,
    onNewChat: (agent: String) -> Unit,
) {
    val logic = LocalLogic.current
    val scope = rememberCoroutineScope()
    val notice = rememberNotice()
    val confirmFullAuto = rememberFullAutoCheck(notice)
    val access by computer.state.watch { it.access }
    var page by remember { mutableStateOf(Page.Main) }
    var isChanging by remember { mutableStateOf(false) }
    val options = rememberModelOptions(computer, sessionKey, session, isWanted = session.model != null && isOnline)
    val efforts = options?.models?.find { it.id == options.model }?.efforts.orEmpty()
    val enabled = access != Access.Read && isOnline && !isChanging

    val run = { action: suspend () -> Unit ->
        scope.launch {
            isChanging = true
            try {
                action()
            } finally {
                isChanging = false
            }
        }
        Unit
    }
    val change = { action: ((ActionResult) -> Unit) -> Unit ->
        run {
            val result = logic.ask(action)
            describe(result)?.let(notice) ?: run { page = Page.Main }
        }
    }
    val chooseMode = { mode: PermissionMode ->
        if (mode.id != session.mode) {
            run {
                if (!mode.fullAuto || confirmFullAuto()) {
                    val result = logic.ask<ActionResult> { computer.setMode(sessionKey, mode.id, it) }
                    if (result == ActionResult.Refused(ErrorCode.Failed)) notice(R.string.mode_not_changed) else describe(result)?.let(notice)
                }
            }
        }
    }
    val chooseAgent = { agent: String ->
        when (agent) {
            session.agent -> page = Page.Main
            !in session.carry -> {
                onClose()
                onNewChat(agent)
            }
            else -> run {
                when (val answer = logic.ask<Answer<String>> { computer.carrySession(sessionKey, agent, it) }) {
                    is Answer.Failed -> describe(answer.result)?.let(notice)
                    is Answer.Got -> {
                        onClose()
                        onOpen(answer.value)
                    }
                }
            }
        }
    }

    val title = when (page) {
        Page.Main -> R.string.session_options
        Page.Agent -> R.string.agent
        Page.Model -> R.string.model
        Page.Effort -> R.string.effort
    }
    Sheet(stringResource(title), onClose, onBack = if (page == Page.Main) null else ({ page = Page.Main })) {
        SheetPage {
            when (page) {
                Page.Main -> {
                    val model = session.model
                    if (model != null) {
                        Group {
                            GroupRow(stringResource(R.string.agent), agentName(session.agent), enabled = enabled) { page = Page.Agent }
                            GroupLine()
                            GroupRow(stringResource(R.string.model), model.ifEmpty { stringResource(R.string.usual) }, enabled = enabled) { page = Page.Model }
                            if (session.effort.isNotEmpty() || efforts.isNotEmpty()) {
                                GroupLine()
                                val effort = session.effort.ifEmpty { stringResource(R.string.usual) }
                                GroupRow(stringResource(R.string.effort), effort, enabled = enabled && efforts.isNotEmpty()) { page = Page.Effort }
                            }
                        }
                    }
                    ModeChoices(session.modes, session.mode, access, enabled, chooseMode)
                    Group { MuteRow(session.muted, enabled) { isMuted -> change { computer.setMuted(sessionKey, isMuted, it) } } }
                }
                Page.Agent -> Group {
                    GroupRows(Agents) { agent ->
                        val note = when (agent) {
                            session.agent -> null
                            in session.carry -> R.string.carries
                            else -> R.string.starts_empty
                        }
                        GroupRow(agentName(agent), note = note?.let { stringResource(it) }, isChosen = agent == session.agent, enabled = enabled) { chooseAgent(agent) }
                    }
                }
                Page.Model -> ModelChoices(options?.models.orEmpty(), options?.model, enabled) { model -> change { computer.setModel(sessionKey, model.id, null, it) } }
                Page.Effort -> EffortChoices(efforts, options?.effort, enabled) { effort -> change { computer.setModel(sessionKey, null, effort.id, it) } }
            }
        }
    }
}

@Composable
private fun MuteRow(isMuted: Boolean, enabled: Boolean, onChange: (Boolean) -> Unit) {
    Row(
        Modifier.toggleable(isMuted, enabled, role = Role.Switch, onValueChange = onChange).fillMaxWidth().heightIn(min = 52.dp).padding(horizontal = 14.dp, vertical = 8.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Column(Modifier.weight(1f)) {
            Text(stringResource(R.string.mute), fontSize = 16.sp, lineHeight = 22.sp)
            Text(stringResource(R.string.mute_hint), color = palette.muted, fontSize = 13.sp, lineHeight = 18.sp)
        }
        val colors = SwitchDefaults.colors(
            uncheckedThumbColor = palette.muted,
            uncheckedTrackColor = palette.grouped,
            uncheckedBorderColor = palette.muted,
        )
        Switch(isMuted, onCheckedChange = null, enabled = enabled, colors = colors)
    }
}

/** Asked again when the choice changed, and as long as the agent has not said what there is. */
@Composable
private fun rememberModelOptions(computer: Computer, sessionKey: String, session: Session, isWanted: Boolean): ModelOptions? {
    val logic = LocalLogic.current
    val options by produceState<ModelOptions?>(null, session.model, session.effort, isWanted) {
        while (isWanted) {
            val answer = logic.ask<Answer<ModelOptions>> { computer.getModelOptions(sessionKey, it) }
            if (answer is Answer.Got) value = answer.value
            if (value?.models?.isNotEmpty() == true) break
            delay(2000)
        }
    }
    return options
}
