package com.ardia.android.browse

import android.app.Application
import android.content.Context
import android.os.Looper
import com.ardia.android.ArdiaRustApp
import com.ardia.android.Launch
import com.ardia.mobile.OpenRequest
import com.ardia.mobile.TabAction
import com.ardia.mobile.TabOrigin
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.util.ReflectionHelpers
import org.robolectric.util.ReflectionHelpers.ClassParameter

@RunWith(RobolectricTestRunner::class)
@Config(
    sdk = [34],
    application = Application::class,
    shadows = [ShadowHeldCookies::class, ShadowDeletion::class, ShadowSiteData::class, ShadowLocationGrants::class],
    instrumentedPackages = ["androidx.webkit"],
)
class EmptyDeckTest {
    private val app = ArdiaRustApp().also {
        ReflectionHelpers.callInstanceMethod<Any>(it, "attach", ClassParameter.from(Context::class.java, RuntimeEnvironment.getApplication().baseContext))
    }
    private lateinit var browser: Browser

    @Before
    fun launch() {
        app.onCreate()
        runMainWhile { app.launch.value is Launch.Opening }
        browser = (app.launch.value as Launch.Ready).browser
        ReflectionHelpers.setField(browser.engine, "multiProfileSupported", true)
    }

    @After
    fun stop() = app.scope.cancel()

    private fun runMainWhile(isWaiting: () -> Boolean) {
        val deadline = System.nanoTime() + 30_000_000_000L
        while (isWaiting()) {
            assertTrue("timed out", System.nanoTime() < deadline)
            shadowOf(Looper.getMainLooper()).idle()
            Thread.sleep(2)
        }
    }

    private fun tab(isPrivate: Boolean): String {
        val request = OpenRequest(url = "https://example.com/", title = null, origin = TabOrigin.TYPED, isPrivate = isPrivate, after = null, selecting = true, spaceId = null, received = null, pinnedKey = null)
        return browser.store.apply(TabAction.Open(request))!!.opened!!.id
    }

    private fun deck(incognito: Boolean) {
        assertTrue(browser.setIncognito(incognito))
        browser.showDeck()
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(Surface.Deck, browser.surface.value)
    }

    private fun shows(surface: Surface, incognito: Boolean) {
        assertEquals(surface to incognito, browser.surface.value to browser.incognito.value)
        shadowOf(Looper.getMainLooper()).idle()
        assertEquals(surface to incognito, browser.surface.value to browser.incognito.value)
    }

    @Test
    fun turningIncognitoOffWithNoRegularTabsShowsStartAndTabsLeadsBack() {
        val secret = tab(isPrivate = true)
        deck(incognito = true)
        browser.toggleDeckIncognito()
        shows(Surface.Start, incognito = false)
        assertFalse(browser.startMayOpenSearch())
        browser.showStart()
        assertTrue(browser.startMayOpenSearch())
        assertEquals(listOf(secret), browser.snapshot.value.privates.map { it.id })
        browser.showTabs()
        shows(Surface.Deck, incognito = true)
        tab(isPrivate = false)
        browser.toggleDeckIncognito()
        shows(Surface.Deck, incognito = false)
    }

    @Test
    fun losingTheLastRegularTabShowsStartWhileIncognitoTabsStayOpen() {
        val secret = tab(isPrivate = true)
        val routes = listOf<(String) -> Unit>(
            { browser.closeTab(it) },
            { browser.store.apply(TabAction.Archive(listOf(it), false)) },
        )
        for (lose in routes) {
            val kept = tab(isPrivate = false)
            val last = tab(isPrivate = false)
            deck(incognito = false)
            browser.closeTab(kept)
            shows(Surface.Deck, incognito = false)
            lose(last)
            runMainWhile { browser.surface.value == Surface.Deck }
            shows(Surface.Start, incognito = false)
            assertEquals(listOf(secret), browser.snapshot.value.privates.map { it.id })
        }
    }

    @Test
    fun closingEverythingOnASideShowsStartOnlyWithNoRegularTabs() {
        tab(isPrivate = false)
        deck(incognito = false)
        browser.closeAll()
        shows(Surface.Start, incognito = false)
        for (close in listOf(browser::closeIncognito, browser::closeAll)) {
            tab(isPrivate = true)
            deck(incognito = true)
            close()
            shows(Surface.Start, incognito = false)
        }
        tab(isPrivate = false)
        val secret = tab(isPrivate = true)
        deck(incognito = true)
        browser.closeTab(secret)
        shows(Surface.Deck, incognito = true)
    }

    @Test
    fun losingTheLastRegularPageOnScreenShowsStart() {
        val secret = tab(isPrivate = true)
        ReflectionHelpers.setField(browser.engine, "multiProfileSupported", false)
        for (lose in listOf<(String) -> Unit>({ browser.closeTab(it) }, { browser.store.apply(TabAction.Archive(listOf(it), false)) })) {
            val shown = browser.openTab("https://shown.example/", TabOrigin.TYPED, isPrivate = false)!!
            runMainWhile { browser.shownPage.value?.id != shown }
            lose(shown)
            runMainWhile { browser.surface.value == Surface.Browsing }
            shows(Surface.Start, incognito = false)
            assertEquals(listOf(secret), browser.snapshot.value.privates.map { it.id })
        }
    }

    @Test
    fun backFromAnIncognitoPageLeadsToItsTabAfterIncognitoWasTurnedOffInSearch() {
        tab(isPrivate = true)
        ReflectionHelpers.getField<MutableStateFlow<Surface>>(browser, "surfaceState").value = Surface.Browsing
        browser.setIncognito(false)
        assertTrue(browser.back())
        shows(Surface.Deck, incognito = true)
    }

    @Test
    fun leavingARegularSearchOverIncognitoTabsShowsStart() {
        tab(isPrivate = true)
        deck(incognito = true)
        browser.newRegularTab()
        shows(Surface.Deck, incognito = false)
        browser.cancelSearch()
        runMainWhile { browser.surface.value == Surface.Deck }
        shows(Surface.Start, incognito = false)
    }
}
