package com.ardia.android.system

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Rect
import android.graphics.RectF
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.glance.ImageProvider

object SearchWidgetIconRenderer {
    private const val GLYPH_START = 0.14f
    private const val GLYPH_END = 0.86f
    private const val WIDGET_GLYPH_SIZE = 160

    @Composable
    fun widgetProvider(context: Context, style: SearchWidgetStyle): ImageProvider =
        remember(context, style.icon, style.iconStyle) {
            ImageProvider(glyphBitmap(context, style.icon, style.iconStyle, WIDGET_GLYPH_SIZE))
        }

    fun glyphBitmap(context: Context, icon: SearchWidgetIcon, style: SearchWidgetIconStyle, size: Int): Bitmap {
        val resource = icon.glyph(style)
        val side = size.coerceAtLeast(1)
        val source = BitmapFactory.decodeResource(
            context.resources,
            resource,
            BitmapFactory.Options().apply { inScaled = false },
        )
        val bitmap = Bitmap.createBitmap(side, side, Bitmap.Config.ARGB_8888)
        if (source != null) {
            val left = (source.width * GLYPH_START).toInt()
            val top = (source.height * GLYPH_START).toInt()
            val right = (source.width * GLYPH_END).toInt()
            val bottom = (source.height * GLYPH_END).toInt()
            val paint = Paint(Paint.ANTI_ALIAS_FLAG or Paint.FILTER_BITMAP_FLAG)
            Canvas(bitmap).drawBitmap(
                source,
                Rect(left, top, right, bottom),
                RectF(0f, 0f, side.toFloat(), side.toFloat()),
                paint,
            )
            source.recycle()
        }
        return bitmap
    }
}
