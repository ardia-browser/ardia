package com.ardia.android.browse

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

@OptIn(ExperimentalCoroutinesApi::class)
class SaveChangesTest {
    @Test
    fun theLastColorIsSavedEvenWhenAnotherSaveCameBetween() = runTest {
        val color = MutableStateFlow("red")
        val saved = mutableListOf<String>()
        fun save() {
            if (saved.lastOrNull() != color.value) saved += color.value
        }
        backgroundScope.launch { color.saveChanges(::save) }
        runCurrent()
        assertEquals(listOf("red"), saved)
        color.value = "blue"
        save()
        color.value = "red"
        advanceTimeBy(THEME_SAVE_GAP_MS + 1)
        assertEquals(listOf("red", "blue", "red"), saved)
    }

    @Test
    fun aColorThatNeverStopsChangingIsSavedAboutOnceASecond() = runTest {
        val color = MutableStateFlow(0)
        val saved = mutableListOf<Int>()
        backgroundScope.launch { color.saveChanges { if (saved.lastOrNull() != color.value) saved += color.value } }
        repeat(600) {
            delay(16)
            color.value += 1
        }
        assertTrue("${saved.size} saves in 9.6 s", saved.size in 9..12)
        advanceTimeBy(2 * THEME_SAVE_GAP_MS + 1)
        assertEquals(color.value, saved.last())
    }
}
