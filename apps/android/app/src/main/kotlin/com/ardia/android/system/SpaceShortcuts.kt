package com.ardia.android.system

import android.content.ComponentName
import android.content.Context
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Typeface
import androidx.core.content.pm.ShortcutInfoCompat
import androidx.core.content.pm.ShortcutManagerCompat
import androidx.core.graphics.drawable.IconCompat
import com.ardia.android.browse.parseTone
import com.ardia.android.ui.spaceGroupColor
import com.ardia.appmodel.SystemLink
import com.ardia.mobile.IconFace
import com.ardia.mobile.Space
import com.ardia.mobile.iconFace

internal object SpaceShortcutPlanner {
    fun choose(spaces: List<Space>, budget: Int): List<Space> {
        if (budget <= 0) return emptyList()
        val valid = spaces.filter { IncomingLinks.isCleanId(it.id) }
        val ordered = valid.filter { it.isDefault } + valid.filter { !it.isDefault }
        return ordered.take(budget)
    }

    fun signature(spaces: List<Space>): String =
        spaces.joinToString(";") { "${it.id}|${it.name}|${it.icon.orEmpty()}|${it.color.orEmpty()}|${if (it.isDefault) 1 else 0}" }
}

class SpaceShortcuts(context: Context) {
    private val appContext = context.applicationContext

    fun publish(spaces: List<Space>): Boolean = runCatching {
        val max = ShortcutManagerCompat.getMaxShortcutCountPerActivity(appContext)
        val budget = (max - STATIC_SHORTCUT_COUNT).coerceIn(0, MAX_DYNAMIC_SHORTCUTS)
        ShortcutManagerCompat.setDynamicShortcuts(appContext, SpaceShortcutPlanner.choose(spaces, budget).map(::shortcutOf))
    }.getOrDefault(false)

    private fun shortcutOf(space: Space): ShortcutInfoCompat {
        val intent = IncomingLinks.intentFor(appContext, SystemLink.Space(space.id))
        intent.component = ComponentName(appContext, IncomingLinks.SHORTCUT_ACTIVITY)
        val label = space.name.ifBlank { "Space" }
        return ShortcutInfoCompat.Builder(appContext, "space:${space.id}")
            .setShortLabel(label)
            .setLongLabel(label)
            .setIcon(IconCompat.createWithBitmap(spaceIcon(space, label)))
            .setIntent(intent)
            .build()
    }

    private fun spaceIcon(space: Space, label: String): Bitmap {
        val size = ICON_SIZE_PX
        val bitmap = Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888)
        val canvas = Canvas(bitmap)
        val background = parseTone(spaceGroupColor(space.color) ?: space.color) ?: DEFAULT_BACKGROUND
        val circle = Paint(Paint.ANTI_ALIAS_FLAG).apply { color = background }
        canvas.drawCircle(size / 2f, size / 2f, size / 2f, circle)
        val emoji = (space.icon?.let(::iconFace) as? IconFace.Emoji)?.text
        val glyph = emoji ?: label.trim().let { if (it.isEmpty()) "S" else it.substring(0, it.offsetByCodePoints(0, 1)).uppercase() }
        val paint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
            color = android.graphics.Color.WHITE
            textAlign = Paint.Align.CENTER
            typeface = Typeface.create(Typeface.DEFAULT, Typeface.BOLD)
            textSize = if (emoji != null) size * 0.52f else size * 0.44f
        }
        val metrics = paint.fontMetrics
        canvas.drawText(glyph, size / 2f, size / 2f - (metrics.ascent + metrics.descent) / 2f, paint)
        return bitmap
    }

    companion object {
        private const val STATIC_SHORTCUT_COUNT = 5
        private const val MAX_DYNAMIC_SHORTCUTS = 10
        private const val ICON_SIZE_PX = 192
        private const val DEFAULT_BACKGROUND = 0xFF5B5BD6.toInt()
    }
}
