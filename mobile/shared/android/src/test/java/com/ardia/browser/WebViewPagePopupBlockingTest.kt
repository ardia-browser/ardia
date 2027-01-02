package com.ardia.browser

import android.app.Application
import android.net.Uri
import android.os.Looper
import android.os.Message
import android.webkit.WebResourceRequest
import android.webkit.WebView
import java.time.Duration
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowWebView

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class WebViewPagePopupBlockingTest {
    private val app: Application = RuntimeEnvironment.getApplication()
    private val engine = DevelopmentWebViewEngine(app)

    @After
    fun tearDown() {
        engine.close("tab-2")
        engine.close("tab-1")
    }

    private class Request(
        private val address: String,
        private val mainFrame: Boolean = true,
        private val redirect: Boolean = false,
        private val gesture: Boolean = false,
    ) : WebResourceRequest {
        override fun getUrl(): Uri = Uri.parse(address)
        override fun isForMainFrame() = mainFrame
        override fun isRedirect() = redirect
        override fun hasGesture() = gesture
        override fun getMethod() = "GET"
        override fun getRequestHeaders() = emptyMap<String, String>()
    }

    private class PopupRuleFilter(
        private val rule: (requestUrl: String, pageUrl: String?) -> Boolean,
    ) : PageFilter {
        var calls = 0

        override fun blocks(requestUrl: String, pageUrl: String?, isMainFrame: Boolean, accept: String?): Boolean = false

        override fun blocksPopup(requestUrl: String, pageUrl: String?): Boolean {
            calls++
            return rule(requestUrl, pageUrl)
        }

        override fun scriptsAtDocumentStart(pageUrl: String): List<String> = emptyList()

        override fun scriptsAtDocumentEnd(pageUrl: String): List<String> = emptyList()
    }

    private fun openTab(id: String, url: String, isPrivate: Boolean = false): Pair<WebViewPage, WebView> {
        val page = WebViewPage(id, isPrivate, engine, PageSetup.fresh(url, VisitKind.Typed, isPrivate = isPrivate), null)
        val web = WebView(app)
        WebViewPage::class.java.getDeclaredField("webView").apply { isAccessible = true }.set(page, web)
        engine.roster.register(page, id)
        return page to web
    }

    private fun openPopupTab(opener: WebViewPage, url: String? = null): Pair<WebViewPage, WebView> {
        val popup = PopupRequest(url, isUserGesture = true, isPrivate = opener.isPrivate, openerId = opener.id, transport = Message.obtain(), openerUrl = opener.popupOpenerUrl())
        val page = WebViewPage("tab-2", opener.isPrivate, engine, PageSetup(url = url, isPrivate = opener.isPrivate), popup)
        val web = WebView(app)
        WebViewPage::class.java.getDeclaredField("webView").apply { isAccessible = true }.set(page, web)
        engine.roster.register(page, "tab-2")
        return page to web
    }

    private fun flushBlockedCounts() {
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(300))
    }

    @Test
    fun anAnchorPopupMatchingAPopupRuleIsBlockedBeforeOpeningAWindow() = runTest(UnconfinedTestDispatcher()) {
        val filter = PopupRuleFilter { url, opener -> url.startsWith("https://popunder.example/") && opener == "https://stream.example/watch" }
        engine.filter = filter
        val (opener, openerWeb) = openTab("tab-1", "https://stream.example/watch")
        val windows = mutableListOf<PageEvent.OpenWindow>()
        backgroundScope.launch { opener.events.collect { if (it is PageEvent.OpenWindow) windows += it } }

        shadowOf(openerWeb).setHitTestResult(ShadowWebView.createHitTestResult(WebView.HitTestResult.SRC_ANCHOR_TYPE, "https://popunder.example/ad"))
        assertFalse(WebViewPageChromeClient(opener).onCreateWindow(openerWeb, false, true, Message.obtain()))
        assertTrue(windows.isEmpty())
        assertEquals(1, filter.calls)
        flushBlockedCounts()
        assertEquals(1, opener.state.value.blockedRequests)

        shadowOf(openerWeb).setHitTestResult(ShadowWebView.createHitTestResult(WebView.HitTestResult.SRC_ANCHOR_TYPE, "https://legit.example/article"))
        assertTrue(WebViewPageChromeClient(opener).onCreateWindow(openerWeb, false, true, Message.obtain()))
        assertEquals(1, windows.size)
        assertEquals("https://stream.example/watch", windows.single().popup.openerUrl)
    }

    @Test
    fun aScriptedPopupBlockedInShouldOverrideUrlLoadingClosesAndCountsOnOpener() = runTest(UnconfinedTestDispatcher()) {
        val filter = PopupRuleFilter { url, opener -> url.startsWith("https://popunder.example/") && opener == "https://stream.example/watch" }
        engine.filter = filter
        val (opener, _) = openTab("tab-1", "https://stream.example/watch")
        val (popupPage, popupWeb) = openPopupTab(opener)
        val events = mutableListOf<PageEvent>()
        backgroundScope.launch { popupPage.events.collect { events += it } }

        val client = WebViewPageClient(popupPage)
        assertTrue(client.shouldOverrideUrlLoading(popupWeb, Request("https://popunder.example/ad")))
        assertTrue("a page never closes inside its own callback", events.none { it is PageEvent.CloseRequested })
        assertTrue(client.shouldOverrideUrlLoading(popupWeb, Request("https://popunder.example/second")))
        assertEquals(403, client.shouldInterceptRequest(popupWeb, Request("https://popunder.example/ad.js", mainFrame = false))?.statusCode)
        assertEquals(1, filter.calls)

        popupPage.historyUpdated(popupWeb, "https://popunder.example/ad", isReload = false)
        flushBlockedCounts()
        assertEquals(listOf(PageEvent.CloseRequested), events)
        assertEquals(1, opener.state.value.blockedRequests)
    }

    @Test
    fun aScriptedPopupBlockedInShouldInterceptRequestReturns403AndClosesInPrivateMode() = runTest(UnconfinedTestDispatcher()) {
        val filter = PopupRuleFilter { url, opener -> url.startsWith("https://popunder.example/") && opener == "https://stream.example/watch" }
        engine.privateFilter = filter
        val (opener, _) = openTab("tab-1", "https://stream.example/watch", isPrivate = true)
        val (popupPage, popupWeb) = openPopupTab(opener)
        val events = mutableListOf<PageEvent>()
        backgroundScope.launch { popupPage.events.collect { events += it } }

        val client = WebViewPageClient(popupPage)
        val response = client.shouldInterceptRequest(popupWeb, Request("https://popunder.example/jump", mainFrame = true))
        assertNotNull(response)
        assertEquals(403, response?.statusCode)
        assertEquals(1, filter.calls)

        flushBlockedCounts()
        assertEquals(listOf(PageEvent.CloseRequested), events)
        assertEquals(1, opener.state.value.blockedRequests)
    }

    @Test
    fun aPopupRedirectingFromAboutBlankIsStillBlockedAgainstTheOpener() = runTest(UnconfinedTestDispatcher()) {
        val filter = PopupRuleFilter { url, opener -> url.startsWith("https://popunder.example/") && opener == "https://stream.example/watch" }
        engine.filter = filter
        val (opener, _) = openTab("tab-1", "https://stream.example/watch")
        val (popupPage, popupWeb) = openPopupTab(opener)
        val events = mutableListOf<PageEvent>()
        backgroundScope.launch { popupPage.events.collect { events += it } }

        popupPage.historyUpdated(popupWeb, "about:blank", isReload = false)
        popupPage.pageFinished(popupWeb, "about:blank")
        events.clear()

        val client = WebViewPageClient(popupPage)
        assertTrue(client.shouldOverrideUrlLoading(popupWeb, Request("https://popunder.example/delayed")))
        flushBlockedCounts()
        assertEquals(listOf(PageEvent.CloseRequested), events)
        assertEquals(1, opener.state.value.blockedRequests)
    }

    @Test
    fun aBridgePageRedirectingWithoutUserGestureIsStillBlockedWithinThePopupWindow() = runTest(UnconfinedTestDispatcher()) {
        val filter = PopupRuleFilter { url, opener -> url.startsWith("https://popunder.example/") && opener == "https://stream.example/watch" }
        engine.filter = filter
        val (opener, _) = openTab("tab-1", "https://stream.example/watch")
        val (popupPage, popupWeb) = openPopupTab(opener)
        val events = mutableListOf<PageEvent>()
        backgroundScope.launch { popupPage.events.collect { events += it } }

        val client = WebViewPageClient(popupPage)
        assertFalse(client.shouldOverrideUrlLoading(popupWeb, Request("https://hop.example/bridge", gesture = false)))
        popupPage.historyUpdated(popupWeb, "https://hop.example/bridge", isReload = false)
        popupPage.pageFinished(popupWeb, "https://hop.example/bridge")
        events.clear()

        assertTrue(client.shouldOverrideUrlLoading(popupWeb, Request("https://popunder.example/ad", gesture = false)))
        flushBlockedCounts()
        assertEquals(listOf(PageEvent.CloseRequested), events)
        assertEquals(1, opener.state.value.blockedRequests)
    }

    @Test
    fun afterThePopupRedirectWindowExpiresAutoNavigationIsNotBlockedAsAPopup() = runTest(UnconfinedTestDispatcher()) {
        val filter = PopupRuleFilter { url, opener -> opener == "https://stream.example/watch" && !url.startsWith("https://stream.example/") }
        engine.filter = filter
        val (opener, _) = openTab("tab-1", "https://stream.example/watch")
        val (popupPage, popupWeb) = openPopupTab(opener, url = "https://stream.example/about")
        val events = mutableListOf<PageEvent>()
        backgroundScope.launch { popupPage.events.collect { events += it } }

        popupPage.historyUpdated(popupWeb, "https://stream.example/about", isReload = false)
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofSeconds(11))

        val client = WebViewPageClient(popupPage)
        assertFalse(client.shouldOverrideUrlLoading(popupWeb, Request("https://other.example/auto", gesture = false)))
        assertNull(client.shouldInterceptRequest(popupWeb, Request("https://other.example/auto", mainFrame = true)))
        flushBlockedCounts()
        assertTrue(events.none { it is PageEvent.CloseRequested })
        assertEquals(0, opener.state.value.blockedRequests)
    }

    @Test
    fun onceALegitimatePopupCommitsSubsequentLinksAreNotTreatedAsPopups() = runTest(UnconfinedTestDispatcher()) {
        val filter = PopupRuleFilter { url, opener -> opener == "https://stream.example/watch" && !url.startsWith("https://stream.example/") }
        engine.filter = filter
        val (opener, _) = openTab("tab-1", "https://stream.example/watch")
        val (popupPage, popupWeb) = openPopupTab(opener, url = "https://stream.example/about")
        val events = mutableListOf<PageEvent>()
        backgroundScope.launch { popupPage.events.collect { events += it } }

        val client = WebViewPageClient(popupPage)
        assertFalse(client.shouldOverrideUrlLoading(popupWeb, Request("https://stream.example/about")))
        assertNull(client.shouldInterceptRequest(popupWeb, Request("https://stream.example/about", mainFrame = true)))
        popupPage.historyUpdated(popupWeb, "https://stream.example/about", isReload = false)

        assertFalse(client.shouldOverrideUrlLoading(popupWeb, Request("https://other.example/page", gesture = true)))
        assertNull(client.shouldInterceptRequest(popupWeb, Request("https://other.example/page", mainFrame = true)))
        flushBlockedCounts()
        assertTrue(events.none { it is PageEvent.CloseRequested })
        assertEquals(0, opener.state.value.blockedRequests)
    }

    @Test
    fun aUserTypedLoadInAPopupTabClearsPendingPopupBlocking() = runTest(UnconfinedTestDispatcher()) {
        engine.filter = PopupRuleFilter { url, _ -> url.startsWith("https://popunder.example/") }
        val (opener, _) = openTab("tab-1", "https://stream.example/watch")
        val (popupPage, popupWeb) = openPopupTab(opener)

        popupPage.load("https://popunder.example/")
        val client = WebViewPageClient(popupPage)
        assertFalse(client.shouldOverrideUrlLoading(popupWeb, Request("https://popunder.example/")))
        assertNull(client.shouldInterceptRequest(popupWeb, Request("https://popunder.example/", mainFrame = true)))
    }

    @Test
    fun aFailingPopupFilterDoesNotBlockOrCrashWindowCreation() = runTest(UnconfinedTestDispatcher()) {
        engine.filter = PopupRuleFilter { _, _ -> throw IllegalStateException("broken filter") }
        val (opener, openerWeb) = openTab("tab-1", "https://stream.example/watch")
        shadowOf(openerWeb).setHitTestResult(ShadowWebView.createHitTestResult(WebView.HitTestResult.SRC_ANCHOR_TYPE, "https://legit.example/"))
        assertTrue(WebViewPageChromeClient(opener).onCreateWindow(openerWeb, false, true, Message.obtain()))
    }
}
