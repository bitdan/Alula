package io.github.bitdan.alula.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LocalLifecycleOwner
import androidx.lifecycle.repeatOnLifecycle
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.protocol.Access
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.ComputerState
import io.github.bitdan.alula.sync.LocalSession

fun ComputerState.find(sessionKey: String?): LocalSession? = sessions.find { it.key == sessionKey }

/** Everything in here belongs to one computer and one session: compose it anew for another. [onShowList] is null when the list is next to it. */
@Composable
fun ChatPane(computer: Computer, sessionKey: String, onShowList: (() -> Unit)?) {
    val logic = LocalLogic.current
    val local by computer.state.watch { it.find(sessionKey) }
    val isOnline by computer.state.watch { it.status == LinkStatus.Online }
    val access by computer.state.watch { it.access }

    DisposableEffect(computer, sessionKey) {
        logic.post { computer.openSession(sessionKey) }
        onDispose { logic.post { computer.closeSession(sessionKey) } }
    }
    val lifecycle = LocalLifecycleOwner.current
    val isUnseen = local?.session?.state == SessionState.Done && isOnline
    LaunchedEffect(lifecycle, isUnseen) {
        if (isUnseen) lifecycle.repeatOnLifecycle(Lifecycle.State.STARTED) { logic.post { computer.markSeen(sessionKey) } }
    }

    Column {
        Header(local, onShowList)
        StatusBanner(computer)
        Box(Modifier.weight(1f)) { ConversationView(computer, sessionKey, local, isOnline) }
        val live = local?.takeUnless { it.isGone }
        when {
            local == null -> Unit
            live == null -> UnsentDraft(computer, sessionKey)
            access == Access.Read -> {
                HorizontalDivider(color = palette.border)
                Text(stringResource(R.string.read_only), Modifier.align(Alignment.CenterHorizontally).padding(14.dp), color = palette.muted, fontSize = 14.sp)
            }
            else -> Composer(computer, sessionKey, live.session, isOnline)
        }
    }
}

@Composable
private fun Header(local: LocalSession?, onShowList: (() -> Unit)?) {
    val session = local?.session
    Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(horizontal = 6.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(48.dp)) {
            if (onShowList != null) SymbolButton(R.drawable.ic_back, stringResource(R.string.sessions), onClick = onShowList)
        }
        Column(Modifier.weight(1f).padding(horizontal = 4.dp), horizontalAlignment = Alignment.CenterHorizontally) {
            Text(
                session?.title.orEmpty(),
                Modifier.semantics { heading() },
                fontSize = 16.sp,
                lineHeight = 22.sp,
                fontWeight = FontWeight.SemiBold,
                maxLines = 1,
                overflow = TextOverflow.Ellipsis,
            )
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                if (session?.fullAuto == true) Icon(painterResource(R.drawable.ic_full_auto), stringResource(R.string.full_auto), Modifier.size(13.dp), palette.warning)
                Text(session?.let(::placeOf).orEmpty(), color = palette.muted, fontSize = 12.sp, lineHeight = 17.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            }
        }
        Box(Modifier.size(48.dp))
    }
    HorizontalDivider(color = palette.border)
}

/** In place of the text box once the session has left the computer: nothing can be sent, but nothing is lost. */
@Composable
private fun UnsentDraft(computer: Computer, sessionKey: String) {
    val logic = LocalLogic.current
    val copy = rememberCopy()
    val text by computer.state.watch { it.drafts[sessionKey].orEmpty() }
    Column {
        HorizontalDivider(color = palette.border)
        Column(Modifier.padding(14.dp), Arrangement.spacedBy(8.dp)) {
            Text(stringResource(R.string.gone_hint), color = palette.muted, fontSize = 13.sp, lineHeight = 18.sp)
            if (text.isNotEmpty()) {
                Text(text, fontSize = 15.sp, lineHeight = 22.sp, maxLines = 6, overflow = TextOverflow.Ellipsis)
                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    SideButton(stringResource(R.string.copy_draft)) { copy(text) }
                    PlainButton(stringResource(R.string.delete_draft)) { logic.post { computer.setDraft(sessionKey, "") } }
                }
            }
        }
    }
}
