package com.ardia.design

import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp

object ToastTokens {
    val minHeight = 45.dp
    val padding = 7.dp
    val horizontalPadding = 11.dp
    val spacing = 9.dp
    val tileSide = minHeight - padding * 2
    val iconSize = 18.dp
    val textSpacing = 1.dp
    val barGap = 8.dp
    val keyboardTopGap = 4.dp
    val maximumCorner = 24.dp
    val minimumCorner = 16.dp
    val defaultCorner = 22.dp
    val actionMinHeight = 31.dp
    val actionVerticalPadding = 5.dp
    val actionHorizontalPadding = 12.dp
    val enterOffset = 20.dp
    const val enterScale = 0.92f
    val exitDrop = 14.dp
    val dismissDistance = 24.dp
    val dismissProjection = 40.dp
    const val projectionFactor = 0.499f
    const val upwardResistance = 0.25f

    val shadow = adaptive(Color.Black.copy(alpha = 0.14f), Color.Black.copy(alpha = 0.45f))
    val shadowElevation = 12.dp

    fun corner(displayCorner: Dp, sideInset: Dp): Dp =
        (displayCorner - sideInset).coerceIn(minimumCorner, maximumCorner)

    fun innerCorner(outer: Dp): Dp = Radius.concentric(outer, padding)
}
