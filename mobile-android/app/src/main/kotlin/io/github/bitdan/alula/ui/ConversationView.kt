package io.github.bitdan.alula.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.text.contextmenu.builder.item
import androidx.compose.foundation.text.contextmenu.modifier.appendTextContextMenuComponents
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.foundation.text.selection.SelectionState
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.rememberUpdatedState
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.R
import io.github.bitdan.alula.protocol.Ability
import io.github.bitdan.alula.protocol.Entry
import io.github.bitdan.alula.protocol.EntryImage
import io.github.bitdan.alula.protocol.ForkScope
import io.github.bitdan.alula.protocol.Session
import io.github.bitdan.alula.protocol.SessionState
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.ConversationView
import io.github.bitdan.alula.sync.LocalSession
import io.github.bitdan.alula.sync.OutgoingMessage
import io.github.bitdan.alula.sync.ViewState
import io.github.bitdan.alula.sync.answersOf
import io.github.bitdan.alula.sync.buildRows
import io.github.bitdan.alula.sync.forkable
import io.github.bitdan.alula.sync.questionsFrom
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.conflate
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext

/** Earlier entries are asked for when this many items are left above. */
private const val LOAD_AHEAD = 12

/** Past the end of any item, which the list turns into its end. */
private const val END = 1_000_000

private object QuoteKey
private object ForwardKey

private class Anchor(val key: Any, val offset: Int)

/** Where the user was reading, by session. Nothing is kept for those that follow the end. */
private val anchors = HashMap<String, Anchor>()

@Composable
fun ConversationView(computer: Computer, sessionKey: String, local: LocalSession?, isOnline: Boolean, canQuote: Boolean, onOpen: (String) -> Unit) {
    val view by computer.state.watch { it.conversations[sessionKey] }
    val outgoing by computer.state.watch { state -> state.outbox.filter { it.sessionKey == sessionKey } }
    val entries = view?.conversation?.entries
    val session = local?.session
    // A session out of the history is empty until its agent has read it back.
    val isReadingBack = isOnline && entries?.isEmpty() == true && session?.state == SessionState.Idle && session.record != null
    val items by rememberItems(entries.orEmpty(), outgoing, session.takeUnless { local?.isGone == true })
    val shown = items
    when {
        entries != null && !isReadingBack || outgoing.isNotEmpty() -> when {
            shown == null -> Unit
            shown.isEmpty() -> Placeholder(R.string.empty_conversation)
            else -> Items(computer, sessionKey, view, session, shown, isOnline, canQuote, onOpen)
        }
        view?.state == ViewState.Missing -> Placeholder(R.string.missing)
        isOnline -> Placeholder(R.string.loading)
        else -> Placeholder(R.string.no_copy)
    }
}

private data class Content(val entries: List<Entry>, val outgoing: List<OutgoingMessage>, val session: Session?)

/** Null until they were made for the first time. Long answers take a while to read, so not on the main thread. */
@Composable
private fun rememberItems(entries: List<Entry>, outgoing: List<OutgoingMessage>, session: Session?) =
    remember { mutableStateOf<List<ChatItem>?>(null) }.also { items ->
        val content by rememberUpdatedState(Content(entries, outgoing, session))
        LaunchedEffect(Unit) {
            val builder = ChatItems()
            snapshotFlow { content }.conflate().collect {
                items.value = withContext(Dispatchers.Default) { builder.build(buildRows(it.entries, it.outgoing, it.session)) }
            }
        }
    }

@Composable
private fun Placeholder(text: Int) {
    Box(Modifier.fillMaxSize().padding(24.dp), contentAlignment = Alignment.Center) {
        Text(stringResource(text), color = palette.muted, fontSize = 15.sp, lineHeight = 22.sp, textAlign = TextAlign.Center)
    }
}

@Composable
private fun Items(
    computer: Computer,
    sessionKey: String,
    view: ConversationView?,
    session: Session?,
    items: List<ChatItem>,
    isOnline: Boolean,
    canQuote: Boolean,
    onOpen: (String) -> Unit,
) {
    val logic = LocalLogic.current
    val scope = rememberCoroutineScope()
    val notice = rememberNotice()
    var whole by remember { mutableStateOf<Entry?>(null) }
    val list = remember {
        val anchor = anchors[sessionKey]
        val index = items.indexOfFirst { it.key == anchor?.key }
        if (anchor == null || index < 0) LazyListState(items.lastIndex, END) else LazyListState(index, anchor.offset)
    }
    val follow = remember { Follow(list, isFollowing = items.none { it.key == anchors[sessionKey]?.key }) }
    val media = LocalMedia.current
    LaunchedEffect(media?.locate, items) {
        val entry = media?.locate ?: return@LaunchedEffect
        val index = items.indexOfFirst { it.key == entry || it.key.startsWith("$entry/") || (it is ChatItem.Outgoing && it.message.id == entry) }
        if (index >= 0) {
            follow.locate(index)
            media.locate = null
        }
    }
    val newestOutgoing = items.findLast { it is ChatItem.Outgoing }?.key

    DisposableEffect(Unit) {
        onDispose {
            val first = list.layoutInfo.visibleItemsInfo.firstOrNull()
            if (follow.isFollowing || first == null) anchors.remove(sessionKey) else anchors[sessionKey] = Anchor(first.key, list.firstVisibleItemScrollOffset)
        }
    }
    // Before the new items are laid out, so nothing is drawn in the wrong place first.
    DisposableEffect(items) {
        follow.itemsChanged(items.lastIndex, newestOutgoing)
        onDispose {}
    }
    LaunchedEffect(follow) { follow.watchUser() }
    LoadEarlier(list, view) { logic.post { computer.loadEarlier(sessionKey) } }

    val entries by rememberUpdatedState(view?.conversation?.entries.orEmpty())
    val open by rememberUpdatedState(onOpen)
    val copy by rememberUpdatedState(rememberCopy())
    val forward = LocalForward.current
    var isForking by remember { mutableStateOf(false) }
    val forkable = remember(entries, session?.fork) { forkable(entries, session?.fork ?: ForkScope.None) }
    val isBusy = session?.state == SessionState.Running || session?.state == SessionState.Asking || session?.state == SessionState.Preparing
    val fork = if (isOnline && !isBusy && !isForking) ForkState.Enabled else ForkState.Disabled
    var reverting by remember { mutableStateOf<Entry?>(null) }
    val actions = remember(computer, sessionKey) {
        ItemActions(
            computer,
            sessionKey,
            showAll = { entry ->
                val full = if (entry.cut == null) entry else logic.ask<Entry?> { computer.fetchEntry(sessionKey, entry.id, it) }
                if (full == null) notice(R.string.load_failed) else whole = full
            },
            retry = { logic.post { computer.retryMessage(it) } },
            discard = { logic.post { computer.discardMessage(it) } },
            useFull = { entry, use ->
                scope.launch {
                    val full = if (entry.cut == null) entry else logic.ask<Entry?> { computer.fetchEntry(sessionKey, entry.id, it) }
                    if (full == null) notice(R.string.load_failed) else use(full)
                }
            },
            useAnswer = { last, send ->
                scope.launch {
                    val answers = answersOf(entries, last.id)
                    // What the computer cut is asked for in full.
                    val texts = answers.orEmpty().map { if (it.cut == null) it else logic.ask<Entry?> { result -> computer.fetchEntry(sessionKey, it.id, result) } }
                    when {
                        answers == null -> notice(R.string.answer_not_here)
                        null in texts -> notice(R.string.load_failed)
                        else -> {
                            val text = texts.joinToString("\n\n") { it?.text.orEmpty().trim() }
                            if (send) forward(Forward(text)) else copy(text)
                        }
                    }
                }
            },
            fork = { last ->
                if (!isForking) {
                    isForking = true
                    scope.launch {
                        try {
                            when (val answer = logic.ask<Answer<String>> { computer.forkSession(sessionKey, last.id, it) }) {
                                is Answer.Failed -> describe(answer.result)?.let(notice)
                                is Answer.Got -> open(answer.value)
                            }
                        } finally {
                            isForking = false
                        }
                    }
                }
            },
            quote = { logic.post { computer.addQuote(sessionKey, it) } },
            revert = { reverting = it },
        )
    }
    val canFinish by computer.state.watch { it.canFinish }
    val revert = when {
        // Whoever may only read can not quote either.
        !canQuote || !canFinish -> ForkState.Hidden
        isOnline && session?.abilities?.contains(Ability.Revert) == true -> ForkState.Enabled
        else -> ForkState.Disabled
    }
    val selection = remember { SelectionState() }
    val quote = stringResource(R.string.quote)
    val label = stringResource(R.string.forward)
    val selectable = Modifier.appendTextContextMenuComponents {
        item(ForwardKey, label) {
            val text = selection.selectedTexts.joinToString("\n") { part -> part.text }
            if (text.isNotBlank()) forward(Forward(text))
            selection.clear()
            close()
        }
        if (!canQuote) return@appendTextContextMenuComponents
        separator()
        item(QuoteKey, quote) {
            val text = selection.selectedTexts.joinToString("\n") { part -> part.text }
            logic.post { computer.addQuote(sessionKey, text) }
            selection.clear()
            close()
        }
    }
    var viewed by remember { mutableStateOf<Pair<List<ViewedPicture>, Int>?>(null) }
    val waiting by rememberUpdatedState(items)
    val source = remember(computer, sessionKey) { PictureSource(logic, computer, sessionKey) }
    val isAutomatic = loadsPictures(LocalPictureLoading.current, LocalContext.current)
    val pictures = remember(source, isOnline, view?.state, isAutomatic) {
        Pictures(source, isOnline && view?.state == ViewState.Current, isAutomatic) { entry, index -> viewed = picturesFrom(entries, waiting, entry, index) }
    }
    CompositionLocalProvider(LocalPictures provides pictures, LocalCanQuote provides canQuote) {
        Box(Modifier.fillMaxSize()) {
            SelectionContainer(selection, selectable) {
                LazyColumn(
                    Modifier.fillMaxSize().onSizeChanged { follow.sizeChanged() },
                    list,
                    PaddingValues(vertical = 12.dp),
                    verticalArrangement = Arrangement.Bottom,
                    horizontalAlignment = Alignment.CenterHorizontally,
                ) {
                    items(items, ChatItem::key, { it::class }) { item ->
                        val space = if (item is ChatItem.Answer) 6.dp else 8.dp
                        Box(Modifier.widthIn(max = 820.dp).fillMaxWidth().padding(horizontal = 16.dp, vertical = space)) {
                            // Whoever may only read can not quote either.
                            val canFork = canQuote && item is ChatItem.Summary && item.entry.id in forkable
                            CompositionLocalProvider(LocalRevert provides revert) { ItemView(item, isOnline, actions, if (canFork) fork else ForkState.Hidden) }
                        }
                    }
                }
            }
            if (view?.isLoadingEarlier == true) Pill(Modifier.align(Alignment.TopCenter)) { Text(stringResource(R.string.loading_earlier), color = palette.muted, fontSize = 13.sp) }
            if (!follow.isFollowing) {
                val isAsked = items.any { it is ChatItem.Asked }
                Pill(Modifier.align(Alignment.BottomCenter), isAsked, onClick = { scope.launch { follow.toEnd() } }) {
                    Icon(painterResource(R.drawable.ic_latest), null, Modifier.size(16.dp))
                    Text(stringResource(if (isAsked) R.string.waiting_for_you else R.string.latest), fontSize = 14.sp)
                }
            }
        }
    }
    viewed?.let { (all, start) -> PictureViewer(pictures, all, start, { media?.showEntry(it) }) { viewed = null } }
    whole?.let { WholeText(it) { whole = null } }
    reverting?.let { entry -> RevertDialog(computer, sessionKey, entry, questionsFrom(entries, entry.id), revert == ForkState.Enabled) { reverting = null } }
}

/** All pictures of the conversation that can be looked at, and where the one at [index] of [entry] is. */
internal fun picturesFrom(entries: List<Entry>, items: List<ChatItem>, entry: String, index: Int): Pair<List<ViewedPicture>, Int>? {
    val unsent = items.filterIsInstance<ChatItem.Outgoing>().map { item -> item.message.id to item.message.images.map { it.picture } }
    val all = ArrayList<ViewedPicture>()
    var start: Int? = null
    for ((id, images) in entries.map { it.id to it.images } + unsent) {
        images.forEachIndexed { at, image ->
            if (image is EntryImage.Here) {
                if (id == entry && at == index) start = all.size
                all += ViewedPicture(id, image)
            }
        }
    }
    return start?.takeIf { it < all.size }?.let { all to it }
}

/**
 * Stays at the end while something is written there, until the user scrolls away from it. Back at the
 * end, it stays there again. In between, the list itself keeps the item at the top where it is.
 */
private class Follow(private val list: LazyListState, isFollowing: Boolean) {
    var isFollowing by mutableStateOf(isFollowing)
        private set
    private var lastIndex = 0
    private var newestOutgoing: Any? = null
    private var isFirst = true

    fun itemsChanged(lastIndex: Int, newestOutgoing: Any?) {
        this.lastIndex = lastIndex
        // Whoever sends something wants to see it.
        if (!isFirst && newestOutgoing != null && newestOutgoing != this.newestOutgoing) isFollowing = true
        this.newestOutgoing = newestOutgoing
        if (isFollowing && !isFirst) toEnd()
        isFirst = false
    }

    /** The keyboard came or went, for example. */
    fun sizeChanged() {
        if (isFollowing) toEnd()
    }

    fun locate(index: Int) {
        isFollowing = false
        list.requestScrollToItem(index)
    }

    fun toEnd() {
        isFollowing = true
        list.requestScrollToItem(lastIndex, END)
    }

    suspend fun watchUser() = snapshotFlow {
        when {
            list.layoutInfo.totalItemsCount == 0 -> isFollowing
            !list.canScrollForward -> true
            list.isScrollInProgress && list.lastScrolledBackward -> false
            else -> null
        }
    }.collectLatest { isAtEnd ->
        // New content is followed at once. When the end stays out of sight, the user unfolded something to read it.
        if (isAtEnd == null) delay(300)
        isFollowing = isAtEnd == true
    }
}

@Composable
private fun LoadEarlier(list: LazyListState, view: ConversationView?, load: () -> Unit) {
    val state by rememberUpdatedState(view)
    LaunchedEffect(list) {
        var asked: String? = null
        snapshotFlow {
            val conversation = state?.conversation
            val isWanted = conversation?.more == true && state?.state == ViewState.Current && state?.isLoadingEarlier == false
            if (isWanted && list.firstVisibleItemIndex < LOAD_AHEAD) conversation.entries.firstOrNull()?.id else null
        }.collect { first ->
            if (first == null) return@collect
            // The computer did not answer the last time.
            if (first == asked) delay(3000)
            asked = first
            load()
        }
    }
}

@Composable
fun Pill(modifier: Modifier, isUrgent: Boolean = false, onClick: (() -> Unit)? = null, content: @Composable () -> Unit) {
    val click = if (onClick == null) Modifier else Modifier.clickable(role = Role.Button, onClick = onClick)
    Row(
        modifier
            .padding(12.dp)
            .shadow(4.dp, CircleShape)
            .clip(CircleShape)
            .background(palette.background)
            .border(1.dp, if (isUrgent) palette.accent else palette.border, CircleShape)
            .then(click)
            .heightIn(min = 40.dp)
            .padding(horizontal = 14.dp),
        Arrangement.spacedBy(6.dp),
        Alignment.CenterVertically,
    ) { content() }
}
