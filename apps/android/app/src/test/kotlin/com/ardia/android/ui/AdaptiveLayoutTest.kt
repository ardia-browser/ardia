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

        val source = ui.resolve("TabDeck.kt").readText().filterNot(Char::isWhitespace).replace(",)", ")")
        val deck = source.substringAfter("funTabDeck(", "").substringBefore("@Composable")
        assertTrue("valdeckBarInsets=WindowInsets.ime.union(WindowInsets.navigationBars)" in deck)
        assertTrue("DeckBar(" in deck.substringAfter("BarPlace(insets=deckBarInsets){", ""))
        val place = ui.resolve("BottomBar.kt").readText().substringAfter("fun BoxScope.BarPlace(", "").substringBefore("}")
        assertTrue(".windowInsetsPadding(insets)" in place)
        val gridCall = deck.substringAfter("TabGrid(", "").substringBefore("DeckCards(")
        assertTrue("deckBarInsets=deckBarInsets" in gridCall)
        val grid = source.substringAfter("funTabGrid(", "").substringBefore("@Composable")
        val padding = grid.substringAfter("LazyVerticalGrid(", "")
            .substringAfter("contentPadding=", "")
            .substringBefore(".asPaddingValues()", "")
        assertEquals(
            "deckBarInsets.only(WindowInsetsSides.Bottom).add(WindowInsets(" +
                "left=TabGridGeometry.SIDE.dp,top=TabGridGeometry.TOP_PADDING.dp,right=TabGridGeometry.SIDE.dp," +
                "bottom=Bar.inset+Bar.height+16.dp))",
            padding,
        )
        val stackBottom = "WindowInsets.navigationBars.asPaddingValues().calculateBottomPadding()"
        val withoutStackBottom = deck.replace(stackBottom, "") + grid
        assertFalse(
            "Defer keyboard inset reads to grid measurement",
            ".calculateBottomPadding(" in withoutStackBottom || ".getBottom(" in withoutStackBottom,
        )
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
