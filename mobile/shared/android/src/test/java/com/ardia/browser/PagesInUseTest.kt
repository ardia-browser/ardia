package com.ardia.browser

import android.net.Uri
import android.webkit.PermissionRequest
import android.webkit.WebView
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PagesInUseTest {
    private class MicrophoneRequest : PermissionRequest() {
        override fun getOrigin(): Uri = Uri.parse("https://call.example")
        override fun getResources(): Array<String> = arrayOf(RESOURCE_AUDIO_CAPTURE)
        override fun grant(resources: Array<String>) = Unit
        override fun deny() = Unit
    }

    @Test
    fun aPageCapturesFromTheGrantUntilItsDocumentEnds() {
        val context = RuntimeEnvironment.getApplication()
        val engine = DevelopmentWebViewEngine(context)
        val page = WebViewPage("call", false, engine, PageSetup.fresh("https://call.example/", VisitKind.Typed), null)
        val web = WebView(context)
        WebViewPage::class.java.getDeclaredField("webView").apply { isAccessible = true }.set(page, web)
        val chrome = WebViewPageChromeClient(page)
        val client = WebViewPageClient(page)
        chrome.onPermissionRequest(MicrophoneRequest())
        assertEquals(emptySet<String>(), engine.inUse.ids)
        page.request.value?.answer(PageRequest.Answer.Accepted)
        assertEquals(setOf("call"), engine.inUse.ids)
        client.doUpdateVisitedHistory(web, "https://call.example/room", false)
        assertEquals(setOf("call"), engine.inUse.ids)
        client.onPageStarted(web, "https://call.example/ended", null)
        assertEquals(emptySet<String>(), engine.inUse.ids)
        chrome.onPermissionRequest(MicrophoneRequest())
        assertEquals(setOf("call"), engine.inUse.ids)
        page.discard()
        assertEquals(emptySet<String>(), engine.inUse.ids)
    }

    @Test
    @Suppress("UNCHECKED_CAST")
    fun aPageWithTypedTextStaysInUseUntilClearedNavigatedOrDiscarded() {
        val context = RuntimeEnvironment.getApplication()
        val engine = DevelopmentWebViewEngine(context)
        val page = WebViewPage("draft", false, engine, PageSetup.fresh("https://draft.example/", VisitKind.Typed), null)
        engine.roster.register(page, "draft")
        val web = WebView(context)
        WebViewPage::class.java.getDeclaredField("webView").apply { isAccessible = true }.set(page, web)
        val typedText = WebViewPage::class.java.getDeclaredField("typedText").apply { isAccessible = true }.get(page) as PageTypedText<Any>
        val client = WebViewPageClient(page)
        val main = Any()
        val iframe = Any()

        assertEquals(emptySet<String>(), engine.inUse.ids)
        typedText.heard("typedText:1", main, isMainFrame = true)
        assertEquals(setOf("draft"), engine.inUse.ids)
        client.doUpdateVisitedHistory(web, "https://draft.example/#section", false)
        assertEquals(setOf("draft"), engine.inUse.ids)
        client.onPageStarted(web, "https://draft.example/next", null)
        assertEquals(setOf("draft"), engine.inUse.ids)
        page.stop()
        assertEquals(setOf("draft"), engine.inUse.ids)
        client.onPageStarted(web, "https://draft.example/next", null)
        assertEquals(setOf("draft"), engine.inUse.ids)
        client.doUpdateVisitedHistory(web, "https://draft.example/next", false)
        assertEquals(emptySet<String>(), engine.inUse.ids)
        typedText.heard("typedText:1", main, isMainFrame = true)
        assertEquals(setOf("draft"), engine.inUse.ids)
        client.onPageStarted(web, "https://draft.example/third", null)
        assertEquals(setOf("draft"), engine.inUse.ids)
        client.onPageCommitVisible(web, "https://draft.example/third")
        assertEquals(emptySet<String>(), engine.inUse.ids)
        typedText.heard("typedText:1", iframe, isMainFrame = false)
        assertEquals(setOf("draft"), engine.inUse.ids)
        typedText.forget(iframe)
        assertEquals(emptySet<String>(), engine.inUse.ids)
        typedText.heard("typedText:1", main, isMainFrame = true)
        assertEquals(setOf("draft"), engine.inUse.ids)
        page.discard()
        assertEquals(emptySet<String>(), engine.inUse.ids)
        typedText.heard("typedText:1", main, isMainFrame = true)
        assertFalse(page.hasTypedText)
        assertEquals(emptySet<String>(), engine.inUse.ids)
    }
}
