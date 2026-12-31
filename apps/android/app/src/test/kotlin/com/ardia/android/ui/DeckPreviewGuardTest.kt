package com.ardia.android.ui

import java.io.File
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class DeckPreviewGuardTest {
    private val ui = File("src/main/kotlin/com/ardia/android/ui")

    @Test
    fun groupPreviewsAreLazyAndKeyedByGroupAcrossGridWidths() {
        val grid = ui.resolve("TabGroupViews.kt").readText().substringAfter("fun DeckGroupsGrid(", "").substringBefore("private fun DeckGroupCard(")
        assertTrue("LazyVerticalGrid(" in grid)
        assertTrue("GridCells.Fixed(grid.columns)" in grid)
        assertTrue("items(groups, key = { it.id }" in grid)
        assertFalse("verticalScroll(" in grid)
    }

    @Test
    fun aTileTapUsesTheLatestOpenActionEvenWhenTheIdStaysTheSame() {
        val tile = ui.resolve("TabDeck.kt").readText().substringAfter("fun GridTile(", "").substringBefore("private fun DeckCard(")
        assertTrue("val latestOpen by rememberUpdatedState(openTile)" in tile)
        assertTrue("onTap = { latestOpen() }" in tile)
        assertTrue("onClick(label = \"Open\") { openTile(); true }" in tile)
    }
}
