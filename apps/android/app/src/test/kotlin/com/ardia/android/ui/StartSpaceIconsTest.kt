package com.ardia.android.ui

import androidx.compose.ui.unit.dp
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class StartSpaceIconsTest {
    private val phone = 363.dp

    @Test
    fun `spaces show their icons when any space has one`() {
        assertTrue(StartSpaceIcons.shown(listOf("🏠", "briefcase", null), phone))
        assertFalse(StartSpaceIcons.shown(listOf(null, null), phone))
    }

    @Test
    fun `icons that would run off the screen give way to dots`() {
        assertTrue(StartSpaceIcons.shown(List(9) { "🏠" }, phone))
        assertFalse(StartSpaceIcons.shown(List(10) { "🏠" }, phone))
    }
}
