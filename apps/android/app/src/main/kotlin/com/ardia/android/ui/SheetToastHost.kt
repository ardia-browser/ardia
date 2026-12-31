package com.ardia.android.ui

import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.navigationBars
import androidx.compose.foundation.layout.widthIn
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.IntOffset
import androidx.compose.ui.unit.IntRect
import androidx.compose.ui.unit.IntSize
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import androidx.compose.ui.window.Popup
import androidx.compose.ui.window.PopupPositionProvider
import com.ardia.design.ToastTokens

internal class SheetToastPosition(private val inset: Int) : PopupPositionProvider {
    override fun calculatePosition(
        anchorBounds: IntRect,
        windowSize: IntSize,
        layoutDirection: LayoutDirection,
        popupContentSize: IntSize,
    ) = IntOffset(
        (windowSize.width - popupContentSize.width) / 2,
        (windowSize.height - popupContentSize.height - inset).coerceAtLeast(0),
    )
}

internal fun keepSheetToast(isIdle: Boolean, current: Boolean, target: Boolean): Boolean =
    !isIdle || current || target

@Composable
internal fun SheetToastHost() {
    val center = LocalToastCenter.current ?: return
    if (!LocalWindowInfo.current.isWindowFocused) return
    val owner = remember { Any() }
    DisposableEffect(center, owner) {
        center.sheetOwner = owner
        onDispose {
            if (center.sheetOwner === owner) center.sheetOwner = null
        }
    }
    val visibility = rememberToastVisibility(center)
    if (!keepSheetToast(visibility.isIdle, visibility.currentState, visibility.targetState)) return
    val density = LocalDensity.current
    val bottom = maxOf(WindowInsets.navigationBars.getBottom(density), WindowInsets.ime.getBottom(density))
    val inset = bottom + with(density) { ToastTokens.barGap.roundToPx() }
    Popup(popupPositionProvider = remember(inset) { SheetToastPosition(inset) }) {
        AnimatedToast(center, visibility, placeAtTop = false, modifier = Modifier.widthIn(max = 640.dp))
    }
}

@Composable
internal fun HostedToast(center: ToastCenter, toast: ArdiaToast, generation: Int, modifier: Modifier = Modifier) {
    ArdiaToastCard(
        toast = toast,
        modifier = modifier,
        generation = generation,
        corner = ToastTokens.defaultCorner,
        onAction = { center.runAction(it) },
        onDismiss = { center.dismiss(it) },
        onHold = { center.hold(ToastHoldReason.Drag) },
        onRelease = { center.release(ToastHoldReason.Drag) },
    )
}
