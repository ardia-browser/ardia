package com.ardia.android.ui

import com.ardia.mobile.DeviceKind
import com.ardia.mobile.SyncView
import com.ardia.mobile.Tab
import com.ardia.mobile.TabGroup
import com.ardia.mobile.TabOrigin
import com.ardia.mobile.ViewDevice
import com.ardia.mobile.ViewPinned
import com.ardia.mobile.ViewProfile
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DeckCardMenuTest {
    private fun tab(
        id: String = "tab-1",
        url: String = "https://example.com",
        isPrivate: Boolean = false,
        spaceId: String? = "personal",
        pinnedKey: String? = null,
    ) = Tab(
        id = id,
        url = url,
        title = "Example",
        faviconUrl = null,
        themeColor = null,
        snapshotFile = null,
        isPrivate = isPrivate,
        pinnedKey = pinnedKey,
        position = 0.0,
        createdMs = 1L,
        lastActiveMs = 1L,
        origin = TabOrigin.TYPED,
        archivedAtMs = null,
        spaceId = spaceId,
        receivedKey = null,
        receivedFromDevice = null,
    )

    private fun profile(id: String, name: String, isDefault: Boolean = false, sendTargets: List<String> = emptyList()) = ViewProfile(
        syncId = id,
        name = name,
        color = null,
        icon = null,
        isDefault = isDefault,
        theme = null,
        sendTargets = sendTargets,
        deviceTabs = emptyList(),
        pinned = ViewPinned(emptyList(), emptyList()),
        bookmarks = emptyList(),
        history = emptyList(),
        loginsOwner = id,
    )

    private fun device(id: String, name: String, kind: DeviceKind = DeviceKind.MAC) = ViewDevice(
        id = id,
        name = name,
        kind = kind,
        lastSeen = 1L,
        isCurrent = false,
        canReceiveTabs = true,
    )

    private fun group(id: String, name: String, vararg tabIds: String) = TabGroup(
        id = id,
        name = name,
        collapsed = false,
        isPrivate = false,
        tabIds = tabIds.toList(),
    )

    @Test
    fun `web tab with sync shows link, send to device, move to space, and group actions`() {
        val personal = profile("personal", "Personal", isDefault = true)
        val work = profile("work", "Work")
        val mac = device("mac-1", "MacBook Pro")
        val reading = group("g-1", "Reading", "tab-1")
        val research = group("g-2", "Research", "tab-2")

        val model = deckCardMenuModel(
            tab = tab(spaceId = "personal"),
            syncEnabled = true,
            profiles = listOf(personal, work),
            currentSpaceId = "personal",
            groups = listOf(reading, research),
            sendDevices = listOf(mac),
        )

        assertTrue(model.showLinkActions)
        assertEquals(listOf(mac), model.sendDevices)
        assertEquals(listOf(work), model.otherSpaces)
        assertEquals(reading, model.currentGroup)
        assertEquals(listOf(research), model.otherGroups)
    }

    @Test
    fun `private tab hides send and move to space while keeping copy, share, and groups`() {
        val personal = profile("personal", "Personal", isDefault = true)
        val work = profile("work", "Work")
        val mac = device("mac-1", "MacBook Pro")
        val group = group("g-p", "Private", "tab-2")

        val model = deckCardMenuModel(
            tab = tab(isPrivate = true, spaceId = null),
            syncEnabled = true,
            profiles = listOf(personal, work),
            currentSpaceId = "personal",
            groups = listOf(group),
            sendDevices = listOf(mac),
        )

        assertTrue(model.showLinkActions)
        assertEquals(emptyList<ViewDevice>(), model.sendDevices)
        assertEquals(emptyList<ViewProfile>(), model.otherSpaces)
        assertNull(model.currentGroup)
        assertEquals(listOf(group), model.otherGroups)
    }

    @Test
    fun `sync off hides send to device and move to space`() {
        val personal = profile("personal", "Personal", isDefault = true)
        val work = profile("work", "Work")
        val mac = device("mac-1", "MacBook Pro")

        val model = deckCardMenuModel(
            tab = tab(),
            syncEnabled = false,
            profiles = listOf(personal, work),
            currentSpaceId = "personal",
            groups = emptyList(),
            sendDevices = listOf(mac),
        )

        assertEquals(emptyList<ViewDevice>(), model.sendDevices)
        assertEquals(emptyList<ViewProfile>(), model.otherSpaces)
    }

    @Test
    fun `non-web tab hides all link actions`() {
        val personal = profile("personal", "Personal", isDefault = true)
        val work = profile("work", "Work")
        val mac = device("mac-1", "MacBook Pro")

        val model = deckCardMenuModel(
            tab = tab(url = "about:blank"),
            syncEnabled = true,
            profiles = listOf(personal, work),
            currentSpaceId = "personal",
            groups = emptyList(),
            sendDevices = listOf(mac),
        )

        assertFalse(model.showLinkActions)
        assertEquals(emptyList<ViewDevice>(), model.sendDevices)
        assertEquals(emptyList<ViewProfile>(), model.otherSpaces)
    }

    @Test
    fun `tab with null or unknown spaceId resolves to default space for move to space`() {
        val personal = profile("personal", "Personal", isDefault = true)
        val work = profile("work", "Work")

        val unassigned = deckCardMenuModel(
            tab = tab(spaceId = null),
            syncEnabled = true,
            profiles = listOf(personal, work),
            currentSpaceId = "work",
            groups = emptyList(),
        )
        assertEquals(listOf(work), unassigned.otherSpaces)

        val unknown = deckCardMenuModel(
            tab = tab(spaceId = "deleted-space"),
            syncEnabled = true,
            profiles = listOf(personal, work),
            currentSpaceId = "work",
            groups = emptyList(),
        )
        assertEquals(listOf(work), unknown.otherSpaces)
    }

    @Test
    fun `send recipient validation rejects device not allowed for bound profile`() {
        val mac = device("mac-1", "MacBook Pro")
        val personal = profile("personal", "Personal", isDefault = true, sendTargets = listOf(mac.id))
        val school = profile("school", "School", sendTargets = emptyList())
        val view = SyncView(
            devices = listOf(mac),
            profiles = listOf(personal, school),
            logins = emptyList(),
            loginsTruncated = false,
            search = null,
            look = null,
        )

        assertTrue(SendToDevice.accepts(view, "personal", mac.id))
        assertFalse(SendToDevice.accepts(view, "school", mac.id))
        assertFalse(SendToDevice.accepts(view, "unknown", mac.id))
        assertFalse(SendToDevice.accepts(null, "personal", mac.id))
    }

    @Test
    fun `move to space distinguishes ungrouped no-op from group removal error`() {
        assertEquals(MoveToSpaceResult.Failed, moveTabToSpaceResult(moved = false, groupRemoval = null))
        assertNull(moveTabToSpaceNotice(MoveToSpaceResult.Failed, "Work"))

        assertEquals(MoveToSpaceResult.Moved, moveTabToSpaceResult(moved = true, groupRemoval = false))
        assertEquals("Moved to Work", moveTabToSpaceNotice(MoveToSpaceResult.Moved, "Work"))

        assertEquals(MoveToSpaceResult.Moved, moveTabToSpaceResult(moved = true, groupRemoval = true))
        assertEquals("Moved to Work", moveTabToSpaceNotice(MoveToSpaceResult.Moved, "Work"))

        assertEquals(MoveToSpaceResult.MovedButGroupRemovalFailed, moveTabToSpaceResult(moved = true, groupRemoval = null))
        assertEquals(
            "Moved to Work, but couldn’t remove from group",
            moveTabToSpaceNotice(MoveToSpaceResult.MovedButGroupRemovalFailed, "Work"),
        )
    }

    @Test
    fun aStaleMenuCannotMoveToARemovedSpace() {
        val profiles = listOf(profile("work", "Work"))
        assertFalse(acceptsSpaceMove("work", emptyList(), listOf("work")))
        assertFalse(acceptsSpaceMove("work", profiles, listOf("home")))
        assertTrue(acceptsSpaceMove("work", profiles, listOf("home", "work")))
        assertTrue(acceptsSpaceMove("work", profiles, emptyList()))
    }
}
