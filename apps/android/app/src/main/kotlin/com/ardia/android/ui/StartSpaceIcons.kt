package com.ardia.android.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.times
import com.ardia.mobile.ViewProfile

object StartSpaceIcons {
    val cell = 34.dp
    val gap = 4.dp
    val clearance = 10.dp

    fun shown(icons: List<String?>, width: Dp): Boolean =
        icons.any { it != null } && icons.size * cell + (icons.size - 1) * gap <= width
}

@Composable
fun StartSpaceRow(spaces: List<ViewProfile>, current: Int, width: Dp, ink: Color, modifier: Modifier = Modifier) {
    val icons = StartSpaceIcons.shown(spaces.map { it.icon }, width)
    Row(
        modifier,
        horizontalArrangement = Arrangement.spacedBy(if (icons) StartSpaceIcons.gap else 6.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        spaces.forEachIndexed { index, space ->
            val active = index == current
            if (icons) {
                Box(
                    Modifier
                        .size(StartSpaceIcons.cell)
                        .clip(CircleShape)
                        .background(if (active) ink.copy(alpha = 0.22f) else Color.Transparent)
                        .alpha(if (active) 1f else 0.75f),
                    contentAlignment = Alignment.Center,
                ) {
                    PickedIcon(space.icon, if (active) 24.dp else 21.dp, ink) { SpaceDot(active, ink) }
                }
            } else {
                SpaceDot(active, ink)
            }
        }
    }
}

@Composable
private fun SpaceDot(active: Boolean, ink: Color) {
    Box(
        Modifier
            .size(if (active) 7.dp else 6.dp)
            .clip(CircleShape)
            .background(ink.copy(alpha = if (active) 0.9f else 0.32f)),
    )
}
