package com.ardia.android.ui

import android.os.Build
import androidx.activity.compose.LocalActivity
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.asPaddingValues
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.safeDrawing
import androidx.compose.foundation.layout.tappableElement
import androidx.compose.runtime.Composable
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableFloatStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.drawWithContent
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.findRootCoordinates
import androidx.compose.ui.layout.onGloballyPositioned
import androidx.compose.ui.layout.positionInRoot
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalView
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

@Composable
internal fun sheetInsets(): WindowInsets = WindowInsets.safeDrawing.only(WindowInsetsSides.Top)

@Composable
internal fun sheetRoom(): Dp = WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding() + 24.dp

@Composable
internal fun LeavesIncognitoOutOfLongScreenshots() {
    val window = LocalView.current.rootView
    val activity = LocalActivity.current ?: return
    if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
        SideEffect { window.scrollCaptureHint = activity.window.decorView.scrollCaptureHint }
    }
}

@Composable
internal fun Modifier.solidNavigationStrip(
    color: Color,
    buttons: Int = WindowInsets.tappableElement.getBottom(LocalDensity.current),
): Modifier {
    LeavesIncognitoOutOfLongScreenshots()
    var top by remember { mutableFloatStateOf(Float.POSITIVE_INFINITY) }
    return onGloballyPositioned { top = it.findRootCoordinates().size.height - it.positionInRoot().y - buttons }
        .drawWithContent {
            drawContent()
            if (top < size.height) drawRect(color, topLeft = Offset(0f, top))
        }
}
