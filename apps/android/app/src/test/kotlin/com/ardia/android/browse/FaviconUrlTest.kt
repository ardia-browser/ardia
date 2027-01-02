package com.ardia.android.browse

import com.ardia.browser.PageState
import com.ardia.mobile.ThemeColorPatch
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test

class FaviconUrlTest {
    @Test
    fun onlyAMeasuredAbsenceClearsTheStoredTheme() {
        assertNull(PageState().themeColorPatch())
        assertEquals(ThemeColorPatch.Clear, PageState(colorsMeasured = true).themeColorPatch())
        assertEquals(ThemeColorPatch.Set("#336699"), PageState(themeColor = 0xFF336699.toInt(), colorsMeasured = true).themeColorPatch())
    }

    @Test
    fun theStoredThemeShowsOnlyUntilThePageIsMeasured() {
        assertEquals(1, PageState(themeColor = 1, backgroundColor = 2).tones().orStored("not a color"))
        assertEquals(2, PageState(backgroundColor = 2, colorsMeasured = true).tones().orStored("not a color"))
        assertNull(PageState(colorsMeasured = true).tones().orStored("#336699"))
    }

    @Test
    fun webIconsAreKept() {
        assertEquals("https://example.org/favicon.ico", storableFaviconUrl("https://example.org/favicon.ico"))
        assertEquals("HTTP://example.org/a.png", storableFaviconUrl("HTTP://example.org/a.png"))
        assertEquals("http://a", storableFaviconUrl("http://a"))
    }

    @Test
    fun iconsTheCoreRefusesAreDropped() {
        listOf(
            null,
            "data:,",
            "data:image/png;base64,AAAA",
            "blob:https://example.org/1",
            "about:blank",
            "javascript:alert(1)",
            "http://",
            "http://é.example/a.ico",
            "https://example.org/a\u0000.ico",
            "https://example.org/\u202Eoci.a",
            "https://example.org/" + "a".repeat(32 * 1024),
        ).forEach { assertNull(it, storableFaviconUrl(it)) }
    }
}
