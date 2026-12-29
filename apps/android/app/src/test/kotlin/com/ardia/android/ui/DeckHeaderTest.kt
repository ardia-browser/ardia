package com.ardia.android.ui

import com.ardia.mobile.TabSpaces
import com.ardia.mobile.ViewPinned
import com.ardia.mobile.ViewProfile
import java.io.File
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DeckHeaderTest {
    private fun profile(id: String, name: String, isDefault: Boolean = false, icon: String? = null) = ViewProfile(
        syncId = id,
        name = name,
        color = null,
        icon = icon,
        isDefault = isDefault,
        theme = null,
        sendTargets = emptyList(),
        deviceTabs = emptyList(),
        pinned = ViewPinned(emptyList(), emptyList()),
        bookmarks = emptyList(),
        history = emptyList(),
        loginsOwner = id,
    )

    @Test
    fun `shows plain Tabs when sync is off or profiles are empty`() {
        val personal = profile("personal", "Personal", isDefault = true)
        assertEquals(
            DeckHeaderState.Plain("Tabs"),
            deckHeaderState(incognito = false, syncEnabled = false, profiles = listOf(personal), spaces = null),
        )
        assertEquals(
            DeckHeaderState.Plain("Tabs"),
            deckHeaderState(incognito = false, syncEnabled = true, profiles = emptyList(), spaces = null),
        )
    }

    @Test
    fun `always shows Incognito when in incognito mode`() {
        val profiles = listOf(profile("personal", "Personal", isDefault = true), profile("work", "Work"))
        assertEquals(
            DeckHeaderState.Plain("Incognito"),
            deckHeaderState(incognito = true, syncEnabled = true, profiles = profiles, spaces = TabSpaces("work", "personal", listOf("personal", "work"))),
        )
    }

    @Test
    fun `shows single space header when sync has one profile`() {
        val personal = profile("personal", "Personal", isDefault = true)
        assertEquals(
            DeckHeaderState.SingleSpace(personal),
            deckHeaderState(incognito = false, syncEnabled = true, profiles = listOf(personal), spaces = null),
        )
    }

    @Test
    fun `shows space menu with active profile when sync has multiple profiles`() {
        val personal = profile("personal", "Personal", isDefault = true, icon = "house")
        val work = profile("work", "Work", icon = "briefcase")
        val play = profile("play", "Play", icon = "🎮")
        val profiles = listOf(personal, work, play)

        val selected = deckHeaderState(
            incognito = false,
            syncEnabled = true,
            profiles = profiles,
            spaces = TabSpaces("work", "personal", listOf("personal", "work", "play")),
        )
        assertEquals(DeckHeaderState.SpaceMenu(work, profiles), selected)

        val fallback = deckHeaderState(
            incognito = false,
            syncEnabled = true,
            profiles = profiles,
            spaces = TabSpaces(null, "personal", listOf("personal", "work", "play")),
        )
        assertEquals(DeckHeaderState.SpaceMenu(personal, profiles), fallback)
    }

    @Test
    fun `parses space icons into symbol or emoji`() {
        assertEquals(ParsedSpaceIcon(null, null), parseSpaceIcon(null))
        assertEquals(ParsedSpaceIcon(null, null), parseSpaceIcon("   "))
        assertEquals(ParsedSpaceIcon("briefcase", null), parseSpaceIcon("symbol:briefcase"))
        assertEquals(ParsedSpaceIcon(null, null), parseSpaceIcon("symbol:"))
        assertEquals(ParsedSpaceIcon(null, null), parseSpaceIcon("ardia-icon:custom"))
        assertEquals(ParsedSpaceIcon("house", null), parseSpaceIcon("house"))
        val emoji = parseSpaceIcon("🚀")
        assertNull(emoji.symbol)
        assertEquals("🚀", emoji.emoji)
    }

    @Test
    fun `steps through spaces with wraparound`() {
        val profiles = listOf(
            profile("personal", "Personal", isDefault = true),
            profile("work", "Work"),
            profile("play", "Play"),
        )
        assertEquals("work", stepSpaceId(profiles, "personal", 1))
        assertEquals("play", stepSpaceId(profiles, "personal", -1))
        assertEquals("personal", stepSpaceId(profiles, "play", 1))
        assertNull(stepSpaceId(listOf(profiles.first()), "personal", 1))
        assertNull(stepSpaceId(profiles, "personal", 0))
    }

    @Test
    fun `cancels pending space switch when navigation interrupts animation`() {
        val gate = SpaceSwitchGate(initialActive = true)
        val token = gate.begin()
        assertNotNull(token)
        assertTrue(gate.canCommit(token!!))

        gate.setActive(false)
        assertFalse(gate.canCommit(token))
        assertNull(gate.begin())

        gate.setActive(true)
        assertFalse(gate.canCommit(token))

        val fresh = gate.begin()
        assertNotNull(fresh)
        assertTrue(gate.canCommit(fresh!!))
    }

    @Test
    fun `rejects superseded and synchronously navigated switches`() {
        val gate = SpaceSwitchGate(initialActive = true)
        val first = gate.begin()!!
        val second = gate.begin()!!
        assertFalse(gate.canCommit(first))
        assertTrue(gate.canCommit(second))

        var onDeck = true
        assertTrue(gate.canCommit(second) { onDeck })
        onDeck = false
        assertFalse(gate.canCommit(second) { onDeck })

        gate.invalidate()
        onDeck = true
        assertFalse(gate.canCommit(second) { onDeck })
    }

    @Test
    fun anOlderSwipeSettlesBeforeTheNewProfileIsPresentedAndObserved() {
        val start = File("src/main/kotlin/com/ardia/android/ui/StartScreen.kt").readText()
        val pager = start.substringAfter("private fun SpacePager(", "")
        val idle = pager.indexOf("snapshotFlow { pager.isScrollInProgress }.first { !it }")
        val align = pager.indexOf("pager.scrollToPage(shownIndex)")
        val observe = pager.indexOf("snapshotFlow { pager.settledPage }")
        assertTrue(idle >= 0 && align > idle && observe > align)
        assertTrue("current = shownSpace ?: currentSpace" in start)
    }
}
