package com.ardia.browser

import android.content.Context
import android.os.Looper
import android.webkit.ValueCallback
import android.webkit.WebView
import java.util.concurrent.TimeUnit
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class WebViewPageThemeColorTest {
    private class ColoredWebView(context: Context) : WebView(context) {
        var theme: String? = null
        var background: String? = null
        var bottomBar = false
        var fullReads = 0
        var themeReads = 0

        override fun getUrl(): String = ADDRESS

        override fun evaluateJavascript(script: String, resultCallback: ValueCallback<String>?) {
            val themeOnly = script == "window.__ardiaReadThemeColors?.()"
            if (!themeOnly && !script.endsWith("(0.0)")) return
            if (themeOnly) themeReads += 1 else fullReads += 1
            val look = JSONObject().put("theme", theme ?: JSONObject.NULL).put("background", background ?: JSONObject.NULL)
            if (!themeOnly) look.put("icon", "https://e.example/icon.png").put("bottomBar", bottomBar)
            resultCallback?.onReceiveValue(JSONObject.quote(look.toString()))
        }
    }

    @Test
    fun liveColorsFollowThePageAndAnUnreadPageKeepsTheStoredOne() {
        val context: Context = RuntimeEnvironment.getApplication()
        val page = WebViewPage("tab-1", false, DevelopmentWebViewEngine(context), PageSetup.fresh(ADDRESS, VisitKind.Typed), null)
        val web = ColoredWebView(context)
        WebViewPage::class.java.getDeclaredField("webView").apply { isAccessible = true }.set(page, web)
        fun colors() = page.state.value.let { Triple(it.themeColor, it.backgroundColor, it.colorsMeasured) }
        fun settle() = shadowOf(Looper.getMainLooper()).idleFor(100, TimeUnit.MILLISECONDS)
        try {
            page.pageStarted(web, ADDRESS)
            web.background = "rgb(255, 255, 255)"
            page.lookChanged(web, themeOnly = true)
            settle()
            assertEquals(Triple(null, null, false), colors())

            web.theme = "rgb(51, 102, 153)"
            web.bottomBar = true
            page.pageFinished(web, ADDRESS)
            assertEquals(Triple(0xFF336699.toInt(), 0xFFFFFFFF.toInt(), true), colors())
            val finished = page.state.value
            shadowOf(Looper.getMainLooper()).idleFor(2, TimeUnit.SECONDS)
            val fullReads = web.fullReads
            val themeReads = web.themeReads

            web.theme = "rgb(17, 34, 51)"
            web.bottomBar = false
            repeat(50) { page.lookChanged(web, themeOnly = true) }
            settle()
            assertEquals(0xFF112233.toInt(), page.state.value.themeColor)
            assertEquals(themeReads + 1, web.themeReads)
            assertEquals(fullReads, web.fullReads)
            assertEquals(finished.faviconUrl, page.state.value.faviconUrl)
            assertEquals(true, page.state.value.hasBottomBar)

            web.theme = null
            web.background = "rgba(0, 0, 0, 0)"
            page.lookChanged(web, themeOnly = true)
            settle()
            assertEquals(Triple(null, null, true), colors())

            web.theme = "rgb(255, 0, 0)"
            page.lookChanged(web, themeOnly = true)
            page.pageStarted(web, ADDRESS)
            settle()
            assertEquals(Triple(null, null, false), colors())
            page.lookChanged(web, themeOnly = true)
            settle()
            assertEquals(0xFFFF0000.toInt(), page.state.value.themeColor)
        } finally {
            page.discard()
        }
    }

    private companion object {
        const val ADDRESS = "https://e.example/"
    }
}
