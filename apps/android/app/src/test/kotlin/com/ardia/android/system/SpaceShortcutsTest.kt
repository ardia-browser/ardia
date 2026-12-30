package com.ardia.android.system

import com.ardia.mobile.Space
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SpaceShortcutsTest {
    private fun space(id: String, name: String = id, isDefault: Boolean = false, icon: String? = null, color: String? = null) = Space(
        id = id,
        name = name,
        color = color,
        icon = icon,
        isDefault = isDefault,
        isCurrent = false,
        openTabs = 0u,
    )

    @Test
    fun budgetCapsHowManySpacesBecomeShortcuts() {
        val spaces = (0 until 20).map { space("space-$it") }
        assertEquals(10, SpaceShortcutPlanner.choose(spaces, 10).size)
        assertEquals(3, SpaceShortcutPlanner.choose(spaces, 3).size)
        assertTrue(SpaceShortcutPlanner.choose(spaces, 0).isEmpty())
        assertTrue(SpaceShortcutPlanner.choose(spaces, -1).isEmpty())
        assertEquals(20, SpaceShortcutPlanner.choose(spaces, 25).size)
    }

    @Test
    fun theDefaultSpaceLeadsAndTheRestKeepOrder() {
        val spaces = listOf(space("b"), space("a", isDefault = true), space("c"))
        assertEquals(listOf("a", "b", "c"), SpaceShortcutPlanner.choose(spaces, 10).map { it.id })
        val secondDefault = listOf(space("b"), space("a", isDefault = true), space("c", isDefault = true))
        assertEquals(listOf("a", "c", "b"), SpaceShortcutPlanner.choose(secondDefault, 10).map { it.id })
    }

    @Test
    fun invalidIdsAreNeverShortcut() {
        val spaces = listOf(space("good"), space("bad id!"), space(""), space("../evil"), space("also-good_1"))
        assertEquals(listOf("good", "also-good_1"), SpaceShortcutPlanner.choose(spaces, 10).map { it.id })
    }

    @Test
    fun signatureTracksIdentityNameIconAndColor() {
        val base = listOf(space("a", name = "Alpha", icon = "rocket", color = "#FF0000"))
        assertEquals(SpaceShortcutPlanner.signature(base), SpaceShortcutPlanner.signature(base))
        assertTrue(
            SpaceShortcutPlanner.signature(base) !=
                SpaceShortcutPlanner.signature(listOf(space("a", name = "Beta", icon = "rocket", color = "#FF0000"))),
        )
        assertTrue(
            SpaceShortcutPlanner.signature(base) !=
                SpaceShortcutPlanner.signature(listOf(space("a", name = "Alpha", icon = "star", color = "#FF0000"))),
        )
        assertTrue(
            SpaceShortcutPlanner.signature(base) !=
                SpaceShortcutPlanner.signature(listOf(space("a", name = "Alpha", icon = "rocket", color = "#00FF00"))),
        )
        assertTrue(
            SpaceShortcutPlanner.signature(base) !=
                SpaceShortcutPlanner.signature(listOf(space("b", name = "Alpha", icon = "rocket", color = "#FF0000"))),
        )
        assertTrue(
            SpaceShortcutPlanner.signature(base) !=
                SpaceShortcutPlanner.signature(listOf(space("a", name = "Alpha", icon = "rocket", color = "#FF0000", isDefault = true))),
        )
    }

    @Test
    fun emptySpaceListHasEmptySignature() {
        assertEquals("", SpaceShortcutPlanner.signature(emptyList()))
        assertTrue(SpaceShortcutPlanner.choose(emptyList(), 10).isEmpty())
    }
}
