package com.ardia.android.theme

import androidx.compose.foundation.Canvas
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.graphics.Brush
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path

@Composable
internal fun WidgetWallpaper(modifier: Modifier) {
    Canvas(modifier) {
        val w = size.width
        val h = size.height
        drawRect(Brush.verticalGradient(listOf(Color(0xFF947ACC), Color(0xFFEFAFBA), Color(0xFFFFDCAA))))
        drawCircle(Color(0xFFFFF0CD), h * 0.16f, Offset(w * 0.75f, h * 0.30f))
        fun ridge(color: Color, start: Float, crest: Float, valley: Float, end: Float) {
            val path = Path().apply {
                moveTo(0f, h * start)
                cubicTo(w * 0.32f, h * crest, w * 0.53f, h * valley, w, h * end)
                lineTo(w, h)
                lineTo(0f, h)
                close()
            }
            drawPath(path, color)
        }
        ridge(Color(0xFFC38DA7), 0.47f, 0.24f, 0.89f, 0.43f)
        ridge(Color(0xFF976DA2), 0.41f, 0.48f, 0.98f, 0.49f)
        ridge(Color(0xFF63548E), 0.73f, 0.98f, 0.49f, 0.72f)
        ridge(Color(0xFF454378), 0.78f, 0.55f, 1.12f, 0.66f)
    }
}
