package io.github.bitdan.alula.ui

import android.content.Context
import android.net.ConnectivityManager
import android.text.format.Formatter
import androidx.activity.compose.BackHandler
import androidx.annotation.DrawableRes
import androidx.annotation.StringRes
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.clickable
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableLongStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.painterResource
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import io.github.bitdan.alula.BuildConfig
import io.github.bitdan.alula.R
import io.github.bitdan.alula.connection.LinkStatus
import io.github.bitdan.alula.platform.clearTransferThumbnails
import io.github.bitdan.alula.platform.openDownloads
import io.github.bitdan.alula.sync.ColorChoice
import io.github.bitdan.alula.sync.KnownAddress
import io.github.bitdan.alula.sync.PairedComputer
import io.github.bitdan.alula.sync.PairedComputers
import io.github.bitdan.alula.sync.PairedSettings
import io.github.bitdan.alula.sync.PairedState
import io.github.bitdan.alula.sync.PictureLoading
import io.github.bitdan.alula.sync.TextSize
import kotlinx.coroutines.launch

private const val LICENSES = "https://github.com/bitdan/Alula/blob/main/mobile-android/README.md#%E7%94%A8%E5%88%B0%E7%9A%84%E5%BA%93"

enum class SettingsPage(@param:StringRes val title: Int, @param:DrawableRes val icon: Int, val color: Color) {
    Computers(R.string.computers, R.drawable.ic_computer, Color(0xff0d7f8f)),
    Notices(R.string.notifications, R.drawable.ic_bell, Color(0xffc93a3e)),
    Look(R.string.look, R.drawable.ic_look, Color(0xffb3620c)),
    Data(R.string.data, R.drawable.ic_data, Color(0xff3b72d9)),
    About(R.string.about, R.drawable.ic_about, Color(0xff8a63b8)),
}

/** When the pictures of conversations come by themselves. */
val LocalPictureLoading = staticCompositionLocalOf { PictureLoading.Always }

fun loadsPictures(choice: PictureLoading, context: Context): Boolean = when (choice) {
    PictureLoading.Always -> true
    PictureLoading.Wifi -> !context.getSystemService(ConnectivityManager::class.java).isActiveNetworkMetered
    PictureLoading.Never -> false
}

/** [page] is null on the first one, which leads to the others. */
@Composable
fun SettingsPages(paired: PairedComputers, state: PairedState, page: SettingsPage?, onPage: (SettingsPage?) -> Unit, onAddComputer: () -> Unit, onDiagnose: (PairedComputer) -> Unit) {
    val back = { onPage(null) }
    BackHandler(enabled = page != null, back)
    Column {
        ListHeader(stringResource(page?.title ?: R.string.settings), onBack = back.takeIf { page != null })
        SheetPage(Modifier.weight(1f)) {
            when (page) {
                null -> Group {
                    GroupRows(SettingsPage.entries) { PageRow(it, noteOf(it, state)) { onPage(it) } }
                }
                SettingsPage.Computers -> {
                    val logic = LocalLogic.current
                    for (item in state.computers) {
                        androidx.compose.runtime.key(item.id) {
                            Group { DesktopUpdateCard(item) }
                            Group { PairedRow(item, onRemove = { logic.post { paired.forget(item.id) } }, onDiagnose = { onDiagnose(item) }) }
                        }
                    }
                    Group { PlainButton(stringResource(R.string.add_computer), Modifier.fillMaxWidth().heightIn(min = 52.dp), onClick = onAddComputer) }
                }
                SettingsPage.Notices -> NotificationSettings(paired, state.settings)
                SettingsPage.Look -> LookSettings(paired, state.settings)
                SettingsPage.Data -> DataSettings(paired, state)
                SettingsPage.About -> AboutPage()
            }
        }
    }
}

@Composable
private fun noteOf(page: SettingsPage, state: PairedState): String = when (page) {
    SettingsPage.Computers -> {
        val online = fromEach(state.computers) { it.status == LinkStatus.Online }
        online.map { (paired, isOnline) -> if (isOnline) "${nameOf(paired)} · ${stringResource(R.string.status_online)}" else nameOf(paired) }.joinToString("\n")
    }
    SettingsPage.Notices -> stringResource(R.string.notifications_note)
    SettingsPage.Look -> stringResource(nameOf(state.settings.colors))
    SettingsPage.Data -> "${stringResource(R.string.load_pictures)} · ${stringResource(nameOf(state.settings.pictures))}"
    SettingsPage.About -> stringResource(R.string.about_note)
}

@Composable
private fun PageRow(page: SettingsPage, note: String, onClick: () -> Unit) = Row(
    Modifier.clickable(role = Role.Button, onClick = onClick).fillMaxWidth().heightIn(min = 60.dp).padding(horizontal = 14.dp, vertical = 10.dp),
    Arrangement.spacedBy(14.dp),
    Alignment.CenterVertically,
) {
    Box(Modifier.size(32.dp).background(page.color, RoundedCornerShape(9.dp)), Alignment.Center) { Icon(painterResource(page.icon), null, Modifier.size(18.dp), Color.White) }
    Column(Modifier.weight(1f)) {
        Text(stringResource(page.title), fontSize = 16.sp, lineHeight = 22.sp)
        Text(note, color = palette.muted, fontSize = 13.sp, lineHeight = 18.sp)
    }
}

@StringRes
private fun nameOf(choice: ColorChoice): Int = when (choice) {
    ColorChoice.System -> R.string.colors_system
    ColorChoice.Light -> R.string.colors_light
    ColorChoice.Dark -> R.string.colors_dark
}

@StringRes
private fun nameOf(size: TextSize): Int = when (size) {
    TextSize.Usual -> R.string.text_usual
    TextSize.Large -> R.string.text_large
    TextSize.Largest -> R.string.text_largest
}

@StringRes
private fun nameOf(loading: PictureLoading): Int = when (loading) {
    PictureLoading.Always -> R.string.load_always
    PictureLoading.Wifi -> R.string.load_wifi
    PictureLoading.Never -> R.string.load_never
}

@Composable
private fun LookSettings(paired: PairedComputers, settings: PairedSettings) {
    val logic = LocalLogic.current
    Group(stringResource(R.string.colors)) {
        GroupRows(ColorChoice.entries) { one ->
            GroupRow(stringResource(nameOf(one)), isChosen = one == settings.colors) { logic.post { paired.changeSettings { it.copy(colors = one) } } }
        }
    }
    Group(stringResource(R.string.text_size)) {
        GroupRows(TextSize.entries) { one ->
            GroupRow(stringResource(nameOf(one)), isChosen = one == settings.textSize) { logic.post { paired.changeSettings { it.copy(textSize = one) } } }
        }
    }
}

@Composable
private fun DataSettings(paired: PairedComputers, state: PairedState) {
    val logic = LocalLogic.current
    val scope = rememberCoroutineScope()
    val context = LocalContext.current
    val notice = rememberNotice()
    var bytes by remember { mutableLongStateOf(0) }
    val count: suspend () -> Unit = { bytes = logic.ask { it(state.computers.sumOf { one -> one.computer.pictureBytes }) } }
    LaunchedEffect(state.computers) { count() }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Group(stringResource(R.string.load_pictures)) {
            GroupRows(PictureLoading.entries) { one ->
                GroupRow(stringResource(nameOf(one)), isChosen = one == state.settings.pictures) { logic.post { paired.changeSettings { it.copy(pictures = one) } } }
            }
        }
        Hint(stringResource(R.string.load_pictures_note))
    }
    Group {
        ButtonRow(stringResource(R.string.picture_cache), stringResource(R.string.picture_cache_note, Formatter.formatFileSize(context, bytes)), stringResource(R.string.clear_cache), bytes > 0) {
            scope.launch {
                logic.ask { it(state.computers.forEach { one -> one.computer.clearPictures() }) }
                count()
            }
        }
        GroupLine()
        ButtonRow(stringResource(R.string.browse_cache), stringResource(R.string.browse_cache_note), stringResource(R.string.clear_cache)) {
            clearTransferThumbnails()
            notice(R.string.browse_cleared)
        }
        ButtonRow(stringResource(R.string.received_files), stringResource(R.string.received_files_note), stringResource(R.string.view)) {
            if (!openDownloads(context)) notice(R.string.transfer_no_app)
        }
    }
}

@Composable
private fun ButtonRow(label: String, note: String, button: String, enabled: Boolean = true, onClick: () -> Unit) =
    Row(Modifier.fillMaxWidth().heightIn(min = 60.dp).padding(horizontal = 14.dp, vertical = 8.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        Column(Modifier.weight(1f)) {
            Text(label, fontSize = 16.sp, lineHeight = 22.sp)
            Text(note, color = palette.muted, fontSize = 13.sp, lineHeight = 18.sp)
        }
        SideButton(button, enabled = enabled, onClick = onClick)
    }

@Composable
private fun AboutPage() {
    val context = LocalContext.current
    val notice = rememberNotice()
    UpdateSettings()
    Group { ButtonRow(stringResource(R.string.licenses), "Alula ${BuildConfig.VERSION_NAME}", stringResource(R.string.view)) { openPage(context, LICENSES)?.let(notice) } }
}

@Composable
private fun PairedRow(item: PairedComputer, onRemove: () -> Unit, onDiagnose: () -> Unit) {
    val name by item.computer.state.watch { it.name.ifEmpty { item.addresses.first() } }
    val status by item.computer.state.watch { it.status }
    val inUse by item.computer.state.watch { it.address }
    var isAsking by remember { mutableStateOf(false) }
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).heightIn(min = 60.dp).padding(start = 14.dp, top = 10.dp, bottom = 8.dp)) {
            Text(name, fontSize = 16.sp, maxLines = 1, overflow = TextOverflow.Ellipsis)
            Text(stringResource(describe(status)), color = palette.muted, fontSize = 13.sp, lineHeight = 18.sp)
        }
        PlainButton(stringResource(R.string.remove_computer)) { isAsking = true }
    }
    Column(Modifier.padding(start = 14.dp, bottom = 6.dp)) {
        // The one in use comes first.
        for (address in item.knownAddresses.sortedByDescending { it.address == inUse }) {
            AddressRow(address, isInUse = address.address == inUse)
        }
        // In line with the text above it.
        PlainButton(stringResource(R.string.diagnosis), Modifier.offset(x = (-14).dp), onClick = onDiagnose)
    }
    if (isAsking) {
        AlertDialog(
            onDismissRequest = { isAsking = false },
            confirmButton = {
                PlainButton(stringResource(R.string.remove_computer)) {
                    isAsking = false
                    onRemove()
                }
            },
            dismissButton = { PlainButton(stringResource(R.string.cancel)) { isAsking = false } },
            title = { Text(stringResource(R.string.remove_computer)) },
            text = { Text(stringResource(R.string.remove_confirm, name)) },
            containerColor = palette.surface,
        )
    }
}

@Composable
private fun AddressRow(known: KnownAddress, isInUse: Boolean) {
    val copy = rememberCopy()
    Row(verticalAlignment = Alignment.CenterVertically) {
        Column(Modifier.weight(1f).padding(vertical = 4.dp)) {
            Text(
                describe(known, isInUse),
                color = if (isInUse) palette.accent else palette.muted,
                fontSize = 13.sp,
                lineHeight = 18.sp,
            )
            Text(known.address, fontFamily = FontFamily.Monospace, fontSize = 13.sp, lineHeight = 18.sp)
        }
        SymbolButton(R.drawable.ic_copy, stringResource(R.string.copy_address, known.address)) { copy(known.address) }
    }
}
