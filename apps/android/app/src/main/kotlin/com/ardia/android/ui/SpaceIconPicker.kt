package com.ardia.android.ui

import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.navigationBarsPadding
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.IconButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.unit.dp
import com.ardia.android.sync.AndroidSync
import com.ardia.android.theme.MaterialType
import com.ardia.design.ArdiaSymbols
import com.ardia.mobile.ViewProfile
import com.ardia.mobile.spaceIconChoices

private const val SAVE_ERROR = "Couldn’t save the icon. Try again."

internal class SpaceIconPickerState {
    var open by mutableStateOf(false)
    var saving by mutableStateOf(false)
        private set
    var failed by mutableStateOf(false)
        private set

    fun dismiss() {
        open = false
        failed = false
    }

    fun pick(notice: (String) -> Unit, save: ((Boolean) -> Unit) -> Unit) {
        if (saving) return
        failed = false
        saving = true
        save { saved ->
            saving = false
            when {
                saved -> dismiss()
                open -> failed = true
                else -> notice(SAVE_ERROR)
            }
        }
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun SpaceIconButton(profile: ViewProfile, sync: AndroidSync, incognito: Boolean, notice: (String) -> Unit) {
    val picker = remember(profile.syncId) { SpaceIconPickerState() }
    val tint = MaterialTheme.colorScheme.onSurface
    IconButton(onClick = { picker.open = true }, modifier = Modifier.semantics { contentDescription = "Change icon for ${profile.name}" }) {
        PickedIcon(profile.icon, 24.dp, tint) { Symbol(ArdiaSymbols.squareStack, size = 24.dp, tint = tint) }
    }
    if (!picker.open) return
    DisposableEffect(picker) { onDispose(picker::dismiss) }
    var query by remember { mutableStateOf("") }
    val choices = remember(query) { spaceIconChoices(query) }
    fun pick(icon: String?) {
        picker.pick(notice) { done -> sync.setSpaceIcon(profile.syncId, icon, done) }
    }
    val surface = MaterialTheme.colorScheme.surfaceContainerLow
    ModalBottomSheet(
        onDismissRequest = picker::dismiss,
        sheetState = rememberModalBottomSheetState(skipPartiallyExpanded = true),
        containerColor = surface,
        contentWindowInsets = { sheetInsets() },
    ) {
        Column(Modifier.fillMaxWidth().solidNavigationStrip(surface).navigationBarsPadding()) {
            Row(Modifier.fillMaxWidth().padding(horizontal = 16.dp), horizontalArrangement = Arrangement.SpaceBetween, verticalAlignment = Alignment.CenterVertically) {
                Text("Space icon", style = MaterialType.titleLarge)
                TextButton(onClick = { pick(null) }, enabled = !picker.saving) { Text("Remove icon") }
            }
            NoPersonalizedLearning(incognito) {
                OutlinedTextField(query, { query = it }, Modifier.fillMaxWidth().padding(horizontal = 16.dp), label = { Text("Search emoji and symbols") }, singleLine = true)
            }
            if (picker.failed) Text(SAVE_ERROR, Modifier.padding(16.dp), color = MaterialTheme.colorScheme.error)
            if (choices.isEmpty()) Text("No matching icons", Modifier.padding(16.dp))
            LazyVerticalGrid(columns = GridCells.Adaptive(48.dp), modifier = Modifier.padding(12.dp)) {
                items(choices, key = { it.icon }) { choice ->
                    IconButton(onClick = { pick(choice.icon) }, enabled = !picker.saving, modifier = Modifier.semantics { contentDescription = choice.title }) {
                        PickedIcon(choice.icon, 26.dp, tint) { Text(choice.title, maxLines = 1) }
                    }
                }
            }
        }
    }
}
