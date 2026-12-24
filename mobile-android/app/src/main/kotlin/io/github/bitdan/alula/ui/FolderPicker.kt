package io.github.bitdan.alula.ui

import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.input.rememberTextFieldState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.foundation.layout.Box
import io.github.bitdan.alula.R
import io.github.bitdan.alula.protocol.ErrorCode
import io.github.bitdan.alula.protocol.Folders
import io.github.bitdan.alula.protocol.Project
import io.github.bitdan.alula.sync.ActionResult
import io.github.bitdan.alula.sync.Answer
import io.github.bitdan.alula.sync.Computer
import io.github.bitdan.alula.sync.folderName
import io.github.bitdan.alula.sync.matches

/** A new object for every try, also for the same folder. */
private class Wanted(val path: String?)

/** Goes through the folders of the computer, one level at a time. */
@Composable
fun ColumnScope.FolderPicker(computer: Computer, onChoose: (Project) -> Unit) {
    val logic = LocalLogic.current
    var wanted by remember { mutableStateOf(Wanted(null)) }
    var answered by remember { mutableStateOf<Wanted?>(null) }
    var failure by remember { mutableStateOf<Int?>(null) }
    var shown by remember { mutableStateOf<Folders?>(null) }
    LaunchedEffect(wanted) {
        val answer = logic.ask<Answer<Folders>> { computer.getFolders(wanted.path, it) }
        failure = when (answer) {
            is Answer.Got -> null
            is Answer.Failed -> if (answer.result == ActionResult.Refused(ErrorCode.NotFound)) R.string.folder_failed else describe(answer.result)
        }
        if (answer is Answer.Got) shown = answer.value
        answered = wanted
    }

    val here = shown
    val path = here?.path
    val folders = here?.folders.orEmpty()
    val isLoading = answered !== wanted
    Box(Modifier.weight(1f, fill = false)) {
        key(path) {
            val query = rememberTextFieldState()
            SheetPage {
                Hint(path ?: stringResource(R.string.this_computer))
                if (folders.size >= SEARCHED_FROM) SearchBox(query)
                if (isLoading) Hint(stringResource(R.string.loading_short)) else failure?.let { Hint(stringResource(it)) }
                if (here == null && !isLoading) SideButton(stringResource(R.string.retry)) { wanted = Wanted(null) }
                val found = folders.filter { folders.size < SEARCHED_FROM || matches(query.text.toString(), it.name) }
                if (path != null || found.isNotEmpty()) {
                    Group {
                        if (path != null) {
                            GroupRow(stringResource(R.string.parent_folder), icon = R.drawable.ic_parent) { wanted = Wanted(here.parent) }
                            if (found.isNotEmpty()) GroupLine()
                        }
                        GroupRows(found) { folder -> GroupRow(folder.name, icon = R.drawable.ic_folder) { wanted = Wanted(folder.path) } }
                    }
                }
                if (here != null && folders.isEmpty()) Hint(stringResource(R.string.no_folders))
                if (here?.more == true) Hint(stringResource(R.string.more_folders))
            }
        }
    }
    // A whole drive is not a project.
    if (path != null && here.parent != null) {
        val name = folderName(path)
        MainButton(stringResource(R.string.use_folder, name), Modifier.fillMaxWidth().padding(horizontal = 16.dp, vertical = 10.dp)) { onChoose(Project(path, name)) }
    }
}
