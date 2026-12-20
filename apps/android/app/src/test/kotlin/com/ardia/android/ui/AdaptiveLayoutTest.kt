package com.ardia.android.ui

import androidx.compose.ui.unit.dp
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class AdaptiveLayoutTest {
    @Test
    fun searchSuggestionsAndTabGridLeaveRoomForSearchFieldsAboveTheKeyboard() {
        val ui = File("src/main/kotlin/com/ardia/android/ui")
        val sheet = ui.resolve("SearchSheet.kt").readText()
        val suggestions = sheet.substringBefore("itemsIndexed(rows,", "").substringAfterLast("LazyColumn(", "")
        assertTrue("Suggestions must yield space to the field", ".weight(1f, fill = false)" in suggestions)

        val deck = ui.resolve("TabDeck.kt").readText()
        assertTrue("val deckBarInsets = WindowInsets.ime.union(WindowInsets.navigationBars)" in deck)
        val bar = deck.substringAfter("BarPlace(insets = deckBarInsets) {", "").substringBefore("\n        }")
        assertTrue("DeckBar(" in bar)
        val place = ui.resolve("BottomBar.kt").readText().substringAfter("fun BoxScope.BarPlace(", "").substringBefore("\n}")
        assertTrue(".windowInsetsPadding(insets)" in place)
        assertTrue("val keyboardOrNavigation = deckBarInsets.asPaddingValues().calculateBottomPadding()" in deck)
        val grid = deck.substringAfter("TabGrid(", "").substringBefore("\n                )")
        assertTrue("bottom = keyboardOrNavigation + Bar.inset + Bar.height" in grid)
        assertTrue("bottom = bottom" in deck.substringAfter("LazyVerticalGrid(", "").substringBefore(") {"))
    }

    @Test
    fun libraryKeepsTabsInNarrowOrShortWindows() {
        assertFalse(useLibraryRail(839.dp, 900.dp))
        assertFalse(useLibraryRail(900.dp, 479.dp))
        assertTrue(useLibraryRail(840.dp, 480.dp))
        assertTrue(useLibraryRail(1200.dp, 800.dp))
    }

    @Test
    fun switchingCategoriesReplacesTheEntireDetailPath() {
        val stack = mutableListOf(SettingsPane.Root, SettingsPane.General, SettingsPane.About)
        stack.selectCategory(SettingsPane.Search)
        stack.selectCategory(SettingsPane.Search)
        assertEquals(listOf(SettingsPane.Root, SettingsPane.Search), stack)
    }

    @Test
    fun reselectingAParentReturnsToItsOverview() {
        val stack = mutableListOf(SettingsPane.Root, SettingsPane.Search, SettingsPane.SearchEngine)
        stack.selectCategory(SettingsPane.Search)
        assertEquals(listOf(SettingsPane.Root, SettingsPane.Search), stack)
    }
}
