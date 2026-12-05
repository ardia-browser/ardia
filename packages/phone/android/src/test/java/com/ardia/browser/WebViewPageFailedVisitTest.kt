package com.ardia.browser

import android.content.Context
import android.webkit.WebView
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.UnconfinedTestDispatcher
import kotlinx.coroutines.test.runTest
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class WebViewPageFailedVisitTest {
    private lateinit var page: WebViewPage
    private lateinit var webView: FailedWebView

    private class FailedWebView(context: Context) : WebView(context) {
        var shownUrl: String? = null

        override fun getUrl(): String? = shownUrl

        override fun reload() = Unit
    }

    @Before
    fun setUp() {
        val context: Context = RuntimeEnvironment.getApplication()
        page = WebViewPage(
            id = "tab-1",
            isPrivate = false,
            engine = DevelopmentWebViewEngine(context),
            setup = PageSetup.fresh("https://example.com/", VisitKind.Typed),
            popup = null,
        )
        webView = FailedWebView(context)
        val field = WebViewPage::class.java.getDeclaredField("webView")
        field.isAccessible = true
        field.set(page, webView)
    }

    @After
    fun tearDown() {
        page.discard()
    }

    private fun failToLoad(url: String) {
        page.pageStarted(webView, url)
        page.failed(webView, url, NetworkFailure.HostNotFound)
        webView.shownUrl = url
        page.pageStarted(webView, url)
        page.historyUpdated(webView, url, false)
        page.pageFinished(webView, url)
    }

    private fun visits(scope: kotlinx.coroutines.CoroutineScope): List<Pair<String, VisitKind>> {
        val visited = mutableListOf<Pair<String, VisitKind>>()
        scope.launch { page.events.collect { if (it is PageEvent.Visited) visited += it.url to it.kind } }
        return visited
    }

    @Test
    fun theErrorPageOfAFailedLoadIsNotAVisitAndThePageLoadedAfterItIs() = runTest(UnconfinedTestDispatcher()) {
        val visited = visits(backgroundScope)
        page.load("https://examfoople.com/")
        failToLoad("https://examfoople.com/")
        assertEquals(emptyList<Pair<String, VisitKind>>(), visited)

        page.load("https://example.com/")
        page.pageStarted(webView, "https://example.com/")
        page.historyUpdated(webView, "https://example.com/", false)
        page.pageFinished(webView, "https://example.com/")
        assertEquals(listOf("https://example.com/" to VisitKind.Typed), visited)
    }

    @Test
    fun aFailedLoadThatLoadsOnTryAgainIsVisitedOnceAsItWasFirstReached() = runTest(UnconfinedTestDispatcher()) {
        val visited = visits(backgroundScope)
        page.load("https://example.com/")
        failToLoad("https://example.com/")
        page.reload()
        failToLoad("https://example.com/")
        assertEquals(emptyList<Pair<String, VisitKind>>(), visited)

        page.reload()
        page.pageStarted(webView, "https://example.com/")
        page.historyUpdated(webView, "https://example.com/", true)
        page.pageFinished(webView, "https://example.com/")
        assertEquals(listOf("https://example.com/" to VisitKind.Typed), visited)

        page.reload()
        page.pageStarted(webView, "https://example.com/")
        page.historyUpdated(webView, "https://example.com/", true)
        assertEquals(1, visited.size)
    }

    @Test
    fun aFailedLoadWhoseTryAgainIsSentToAnotherAddressIsVisitedThere() = runTest(UnconfinedTestDispatcher()) {
        val visited = visits(backgroundScope)
        page.load("https://example.com/")
        failToLoad("https://example.com/")
        assertEquals(emptyList<Pair<String, VisitKind>>(), visited)

        page.reload()
        page.pageStarted(webView, "https://www.example.com/")
        page.historyUpdated(webView, "https://www.example.com/", true)
        page.pageFinished(webView, "https://www.example.com/")
        assertEquals(listOf("https://www.example.com/" to VisitKind.Typed), visited)
    }

    @Test
    fun aTryAgainSentToAnotherAddressThatAlsoFailsKeepsHowThePageWasFirstReached() = runTest(UnconfinedTestDispatcher()) {
        val visited = visits(backgroundScope)
        page.load("https://example.com/")
        failToLoad("https://example.com/")

        page.reload()
        page.pageStarted(webView, "https://www.example.com/")
        page.failed(webView, "https://www.example.com/", NetworkFailure.HostNotFound)
        webView.shownUrl = "https://www.example.com/"
        page.pageStarted(webView, "https://www.example.com/")
        page.historyUpdated(webView, "https://www.example.com/", true)
        page.pageFinished(webView, "https://www.example.com/")
        assertEquals(emptyList<Pair<String, VisitKind>>(), visited)

        page.reload()
        page.pageStarted(webView, "https://www.example.com/")
        page.historyUpdated(webView, "https://www.example.com/", true)
        page.pageFinished(webView, "https://www.example.com/")
        assertEquals(listOf("https://www.example.com/" to VisitKind.Typed), visited)
    }

    @Test
    fun aReloadThatFailsOnAPageAlreadyVisitedAddsNoVisitWhenItLoadsAgain() = runTest(UnconfinedTestDispatcher()) {
        val visited = visits(backgroundScope)
        page.load("https://example.com/")
        webView.shownUrl = "https://example.com/"
        page.pageStarted(webView, "https://example.com/")
        page.historyUpdated(webView, "https://example.com/", false)
        page.pageFinished(webView, "https://example.com/")
        assertEquals(1, visited.size)

        page.reload()
        failToLoad("https://example.com/")
        page.reload()
        page.pageStarted(webView, "https://example.com/")
        page.historyUpdated(webView, "https://example.com/", true)
        page.pageFinished(webView, "https://example.com/")
        assertEquals(1, visited.size)
    }
}
