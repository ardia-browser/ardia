package com.ardia.android.ui

import org.junit.Assert.assertEquals
import org.junit.Test

class AppIconPaneTest {
    @Test
    fun `flat suffix maps to paint style and base ids map to minimal style`() {
        assertEquals(AppIconStyle.Minimal, styleOf("default"))
        assertEquals(AppIconStyle.Minimal, styleOf("midnight"))
        assertEquals(AppIconStyle.Paint, styleOf("default-flat"))
        assertEquals(AppIconStyle.Paint, styleOf("midnight-flat"))
    }

    @Test
    fun `summaries and spoken names distinguish paint icons from minimal icons`() {
        assertEquals("Default", appIconSummary("default"))
        assertEquals("Default, Paint", appIconSummary("default-flat"))
        assertEquals("Midnight", appIconSpokenName("midnight"))
        assertEquals("Midnight, paint", appIconSpokenName("midnight-flat"))
    }
}
