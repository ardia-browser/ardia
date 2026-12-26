package com.ardia.android.ui

import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.ime
import androidx.compose.foundation.layout.imeAnimationTarget
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalWindowInfo
import androidx.compose.ui.unit.IntSize
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull

internal class KeyboardRoom {
    private val rooms = HashMap<IntSize, Int>()

    fun expected(window: IntSize): Int = rooms[window] ?: 0

    fun settled(window: IntSize, room: Int) {
        rooms[window] = room
    }

    fun forget(window: IntSize) {
        rooms.remove(window)
    }

    companion object {
        val app = KeyboardRoom()
    }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun OpensWithItsKeyboard(serial: Long, pull: SearchPull, reduceMotion: Boolean, rooms: KeyboardRoom = KeyboardRoom.app) {
    val density = LocalDensity.current
    val window = LocalWindowInfo.current
    val ime = WindowInsets.ime
    val target = WindowInsets.imeAnimationTarget
    LaunchedEffect(serial) {
        if (!reduceMotion) pull.open(rooms.expected(window.containerSize))
        val comes = withContext(Dispatchers.Main) {
            withTimeoutOrNull(SearchDismiss.KEYBOARD_RETURN_MILLIS) {
                snapshotFlow { maxOf(ime.getBottom(density), target.getBottom(density)) }.first { it > 0 }
            }
        }
        if (comes == null) rooms.forget(window.containerSize)
        snapshotFlow { Triple(window.containerSize, ime.getBottom(density), target.getBottom(density)) }.collect { (size, now, end) ->
            if (now > 0 && now == end) rooms.settled(size, now)
        }
    }
}
