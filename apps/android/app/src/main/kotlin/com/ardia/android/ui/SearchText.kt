package com.ardia.android.ui

import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.unit.dp
import com.ardia.android.theme.MaterialType

internal data class TypedSearch(val query: String, val incognito: Boolean, val placeholder: String)

@Composable
internal fun SearchText(search: TypedSearch?, modifier: Modifier, focused: Boolean, onQuery: (String) -> Unit) {
    val scheme = MaterialTheme.colorScheme
    val keyboard = LocalSoftwareKeyboardController.current
    LeavesWithItsKeyboard(search, modifier) { shown, leaving ->
        val focus = remember { FocusRequester() }
        LaunchedEffect(leaving) {
            if (focused && !leaving) {
                focus.requestFocus()
                keyboard?.show()
            }
        }
        Box(Modifier.fillMaxWidth().padding(horizontal = 8.dp), contentAlignment = Alignment.CenterStart) {
            if (shown.query.isEmpty()) Text(shown.placeholder, style = MaterialType.bodyLarge, color = scheme.onSurfaceVariant)
            NoPersonalizedLearning(shown.incognito) {
                BasicTextField(
                    value = shown.query,
                    onValueChange = { if (!leaving) onQuery(it) },
                    singleLine = true,
                    textStyle = MaterialType.bodyLarge.copy(color = scheme.onSurface),
                    cursorBrush = SolidColor(scheme.primary),
                    modifier = Modifier.fillMaxWidth().focusRequester(focus),
                )
            }
        }
    }
}
