package com.ardia.android.media

import com.ardia.android.browse.Surface
import com.ardia.android.ui.FloatVideoScript
import com.ardia.browser.PageMediaSessionItem
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FloatRulesTest {
    private fun media(playing: Boolean = true, hasVideo: Boolean = true, isPrivate: Boolean = false) = PageMediaSessionItem(
        pageId = "tab-1",
        isPrivate = isPrivate,
        playing = playing,
        hasVideo = hasVideo,
        title = "Video",
        artist = "",
        artworkUrl = null,
        durationMs = 60_000,
        positionMs = 0,
        rate = 1f,
        sampledAtWallMs = 1.0,
        startedAtWallMs = 2.0,
        canPrevious = false,
        canNext = false,
    )

    @Test
    fun pageIdOnlyExistsWhileBrowsing() {
        assertTrue(FloatRules.pageId(Surface.Browsing, "a") == "a")
        assertNull(FloatRules.pageId(Surface.Deck, "a"))
        assertNull(FloatRules.pageId(Surface.Start, "a"))
        assertNull(FloatRules.pageId(Surface.Browsing, null))
    }

    @Test
    fun leavingThroughTheDeckStillCountsAsSwitchingAway() {
        assertEquals("tab-1", FloatRules.departure("tab-1", "tab-2"))
        assertNull(FloatRules.departure("tab-1", null))
        assertNull(FloatRules.departure("tab-1", "tab-1"))
        assertNull(FloatRules.departure(null, "tab-2"))
        assertNull(FloatRules.departure(null, null))
    }

    @Test
    fun privateOwnersAreAdmittedWithoutTheSpaceFilter() {
        assertTrue(FloatRules.admits(ownerIsPrivate = true, everySpace = false, spaceHeld = false))
        assertTrue(FloatRules.admits(ownerIsPrivate = false, everySpace = true, spaceHeld = false))
        assertTrue(FloatRules.admits(ownerIsPrivate = false, everySpace = false, spaceHeld = true))
        assertFalse(FloatRules.admits(ownerIsPrivate = false, everySpace = false, spaceHeld = false))
    }

    @Test
    fun floatScrollScriptFindsThePlayingVideo() {
        val script = FloatVideoScript.scrollPlayingVideo
        assertTrue("querySelectorAll('video')" in script)
        assertTrue("contentDocument" in script)
        assertTrue("scrollIntoView" in script)
        assertTrue("block:'center'" in script)
    }

    @Test
    fun openingDownloadsCancelsTheSearchBeforeLeavingIncognito() {
        val main = java.io.File("src/main/kotlin/com/ardia/android/MainActivity.kt").readText().replace("\r\n", "\n")
        val branch = main.substringAfter("LinkAction.Downloads ->").substringBefore("LinkAction.OpenSpace")
        val cancel = branch.indexOf("cancelSearch()")
        val incognito = branch.indexOf("setIncognito(false)")
        assertTrue(cancel >= 0 && incognito > cancel)
    }

    @Test
    fun floatRevalidationComparesAgainstTheDisplayedPage() {
        val browser = java.io.File("src/main/kotlin/com/ardia/android/browse/Browser.kt").readText().replace("\r\n", "\n")
        val revalidate = browser.substringAfter("private fun revalidateFloat()").substringBefore("\n    }")
        assertTrue("FloatRules.pageId(" in revalidate)
        val appRoot = java.io.File("src/main/kotlin/com/ardia/android/ui/AppRoot.kt").readText().replace("\r\n", "\n")
        assertTrue("FloatingVideoOverlay(browser, FloatRules.pageId(" in appRoot)
    }

    @Test
    fun forgetEverythingClearsLocalDataBeforeAwaitingTheIndex() {
        val browser = java.io.File("src/main/kotlin/com/ardia/android/browse/Browser.kt").readText().replace("\r\n", "\n")
        val forget = browser.substringAfter("private suspend fun forgetEverything").substringBefore("\n    fun persistShown")
        val local = forget.indexOf("clearBrowsingData")
        val index = forget.indexOf("searchIndexer.forgetTabs")
        assertTrue(local >= 0 && index > local)
    }

    @Test
    fun tabsInUseProtectsTheFloatingPage() {
        val browser = java.io.File("src/main/kotlin/com/ardia/android/browse/Browser.kt").readText().replace("\r\n", "\n")
        val tabsInUse = browser.substringAfter("fun tabsInUse()").substringBefore("\n    }")
        assertTrue("floatingState.value" in tabsInUse)
    }

    @Test
    fun automaticVideoNeedsBothPreferencesAndVideo() {
        assertTrue(FloatRules.allowsAutomaticVideo(media(), miniPlayer = true, automatic = true))
        assertFalse(FloatRules.allowsAutomaticVideo(media(), miniPlayer = false, automatic = true))
        assertFalse(FloatRules.allowsAutomaticVideo(media(), miniPlayer = true, automatic = false))
        assertFalse(FloatRules.allowsAutomaticVideo(media(hasVideo = false), miniPlayer = true, automatic = true))
        assertFalse(FloatRules.allowsAutomaticVideo(null, miniPlayer = true, automatic = true))
    }

    @Test
    fun switchingAwayFromAPlayingVideoFloatsIt() {
        assertTrue(
            FloatRules.shouldFloat(
                previousId = "tab-1", currentId = "tab-2", media = media(),
                miniPlayer = true, automatic = true,
                previousIsPrivate = false, viewingPrivate = false,
                dismissed = false, admits = true,
            ),
        )
    }

    @Test
    fun pausedAudioOnlyOrSameTabNeverFloats() {
        fun floats(media: PageMediaSessionItem?, previousId: String? = "tab-1", currentId: String? = "tab-2") = FloatRules.shouldFloat(
            previousId = previousId, currentId = currentId, media = media,
            miniPlayer = true, automatic = true,
            previousIsPrivate = false, viewingPrivate = false,
            dismissed = false, admits = true,
        )
        assertFalse(floats(media(playing = false)))
        assertFalse(floats(media(hasVideo = false)))
        assertFalse(floats(null))
        assertFalse(floats(media(), previousId = "tab-1", currentId = "tab-1"))
        assertFalse(floats(media(), previousId = null))
        assertFalse(floats(media(), currentId = null))
    }

    @Test
    fun privateMismatchDismissedAndForeignSpacesNeverFloat() {
        fun floats(previousIsPrivate: Boolean, viewingPrivate: Boolean, dismissed: Boolean, admits: Boolean) = FloatRules.shouldFloat(
            previousId = "tab-1", currentId = "tab-2", media = media(isPrivate = previousIsPrivate),
            miniPlayer = true, automatic = true,
            previousIsPrivate = previousIsPrivate, viewingPrivate = viewingPrivate,
            dismissed = dismissed, admits = admits,
        )
        assertFalse(floats(previousIsPrivate = true, viewingPrivate = false, dismissed = false, admits = true))
        assertFalse(floats(previousIsPrivate = false, viewingPrivate = true, dismissed = false, admits = true))
        assertTrue(floats(previousIsPrivate = true, viewingPrivate = true, dismissed = false, admits = true))
        assertFalse(floats(previousIsPrivate = false, viewingPrivate = false, dismissed = true, admits = true))
        assertFalse(floats(previousIsPrivate = false, viewingPrivate = false, dismissed = false, admits = false))
    }

    @Test
    fun aPausedFloatStaysUntilItStopsBeingVideo() {
        fun still(media: PageMediaSessionItem?, fullscreen: Boolean = false) = FloatRules.stillFloats(
            floatingId = "tab-1", currentId = "tab-2", media = media,
            miniPlayer = true, automatic = true,
            floatingIsPrivate = false, viewingPrivate = false,
            dismissed = false, admits = true, fullscreen = fullscreen,
        )
        assertTrue(still(media(playing = false)))
        assertTrue(still(media(playing = true)))
        assertFalse(still(null))
        assertFalse(still(media(hasVideo = false)))
        assertFalse(still(media(), fullscreen = true))
        assertFalse(
            FloatRules.stillFloats(
                floatingId = "tab-1", currentId = "tab-1", media = media(),
                miniPlayer = true, automatic = true,
                floatingIsPrivate = false, viewingPrivate = false,
                dismissed = false, admits = true, fullscreen = false,
            ),
        )
    }
}
