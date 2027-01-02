package com.ardia.android.reading

import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.remember
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.unit.LayoutDirection

object ReadingDirection {
    fun of(texts: List<String>): LayoutDirection? {
        var leftToRight = 0
        var rightToLeft = 0
        for (text in texts) {
            text.codePoints().forEach { point ->
                if (!Character.isLetter(point)) return@forEach
                when (Character.getDirectionality(point)) {
                    Character.DIRECTIONALITY_LEFT_TO_RIGHT -> leftToRight += 1
                    Character.DIRECTIONALITY_RIGHT_TO_LEFT, Character.DIRECTIONALITY_RIGHT_TO_LEFT_ARABIC -> rightToLeft += 1
                }
            }
        }
        return when {
            leftToRight == 0 && rightToLeft == 0 -> null
            rightToLeft >= leftToRight -> LayoutDirection.Rtl
            else -> LayoutDirection.Ltr
        }
    }
}

@Composable
fun InReadingDirection(texts: List<String>, content: @Composable () -> Unit) {
    val direction = remember(texts) { ReadingDirection.of(texts) } ?: LocalLayoutDirection.current
    CompositionLocalProvider(LocalLayoutDirection provides direction, content = content)
}

@Composable
fun InReadingDirection(text: String, content: @Composable () -> Unit) {
    val direction = remember(text) { ReadingDirection.of(listOf(text)) } ?: LocalLayoutDirection.current
    CompositionLocalProvider(LocalLayoutDirection provides direction, content = content)
}
