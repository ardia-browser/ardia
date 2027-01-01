package com.ardia.phone

import android.app.Activity
import android.content.Context
import android.graphics.Canvas
import android.graphics.Color
import android.graphics.Point
import android.graphics.Rect
import android.graphics.SurfaceTexture
import android.os.CancellationSignal
import android.os.Looper
import android.view.ScrollCaptureCallback
import android.view.ScrollCaptureSession
import android.view.ScrollCaptureTarget
import android.view.Surface
import android.view.View
import android.webkit.ValueCallback
import android.webkit.WebView
import android.widget.FrameLayout
import com.ardia.browser.DevelopmentWebViewEngine
import com.ardia.browser.PageSetup
import com.ardia.browser.VisitKind
import com.ardia.browser.WebViewPage
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class PageFrameCaptureTest {
    private class AnsweringWebView(context: Context) : WebView(context) {
        val evaluated = mutableListOf<String>()
        var whenAsked: () -> Unit = {}

        override fun getUrl() = "https://example.com/"

        override fun draw(canvas: Canvas) = canvas.drawColor(Color.BLUE)

        override fun evaluateJavascript(script: String, resultCallback: ValueCallback<String>?) {
            evaluated += script
            whenAsked()
            resultCallback?.onReceiveValue(when {
                script == PageScrollScripts.ZOOMED -> "0"
                script.contains("__ardiaDockViewport") -> "\"{}\""
                else -> "1"
            })
        }
    }

    private val activity: Activity = Robolectric.buildActivity(Activity::class.java).setup().get()
    private val engine = DevelopmentWebViewEngine(activity)
    private val frame = PageFrame(activity).also(activity::setContentView)

    private fun settle() {
        shadowOf(Looper.getMainLooper()).idle()
        val window = activity.window.decorView
        window.measure(View.MeasureSpec.makeMeasureSpec(1080, View.MeasureSpec.EXACTLY), View.MeasureSpec.makeMeasureSpec(2000, View.MeasureSpec.EXACTLY))
        window.layout(0, 0, 1080, 2000)
        shadowOf(frame).setGlobalVisibleRect(Rect(0, 0, frame.width, frame.height))
    }

    private fun page(id: String, isPrivate: Boolean, url: String = "https://example.com/"): WebViewPage {
        val page = WebViewPage(id, isPrivate, engine, PageSetup.fresh(url, VisitKind.Typed), null)
        val web = AnsweringWebView(activity).apply {
            right = 1080
            bottom = 1900
        }
        fun field(name: String) = WebViewPage::class.java.getDeclaredField(name).apply { isAccessible = true }
        field("webView").set(page, web)
        @Suppress("UNCHECKED_CAST")
        (field("mutableView").get(page) as MutableStateFlow<View?>).value = web
        return page
    }

    private fun web(page: WebViewPage) = page.view.value as AnsweringWebView

    private fun show(page: WebViewPage, view: View? = page.view.value) {
        frame.page = page
        frame.show(view)
        settle()
    }

    private fun targets(): List<ScrollCaptureTarget> {
        val found = mutableListOf<ScrollCaptureTarget>()
        frame.dispatchScrollCaptureSearch(Rect(0, 0, frame.width, frame.height), Point()) { found += it }
        return found
    }

    private fun callback(): ScrollCaptureCallback = targets().single().callback

    private fun offered(): Boolean {
        var bounds: Rect? = null
        callback().onScrollCaptureSearch(CancellationSignal()) { bounds = it }
        settle()
        return !bounds!!.isEmpty
    }

    private fun session() = ScrollCaptureSession(Surface(SurfaceTexture(0)), Rect(0, 0, frame.width, frame.height), Point())

    @Test
    fun aRegularPageIsOfferedByTheFrameAloneAndNotByWebViewsOwnCapture() {
        show(page("regular", isPrivate = false))
        assertEquals(frame, targets().single().containingView)
        assertTrue(offered())
    }

    @Test
    fun anIncognitoTabIsNeverOfferedWhicheverHalfOfASwitchHasLanded() {
        val regular = page("regular", isPrivate = false)
        val incognito = page("incognito", isPrivate = true)
        show(incognito)
        assertFalse(offered())
        val elsewhere = FrameLayout(activity).apply { addView(web(regular)) }
        activity.addContentView(elsewhere, FrameLayout.LayoutParams(FrameLayout.LayoutParams.MATCH_PARENT, FrameLayout.LayoutParams.MATCH_PARENT))
        show(regular, incognito.view.value)
        assertFalse(offered())
        show(incognito, regular.view.value)
        assertFalse(offered())
        show(regular)
        assertTrue(offered())
        web(regular).whenAsked = { frame.page = incognito }
        assertFalse(offered())
    }

    @Test
    fun aSwitchToIncognitoDuringACaptureGivesNoRows() {
        val regular = page("regular", isPrivate = false)
        show(regular)
        val capture = callback()
        capture.onScrollCaptureStart(session(), CancellationSignal()) {}
        settle()
        val incognito = page("incognito", isPrivate = true)
        show(incognito)
        web(incognito).evaluated.clear()
        var rows: Rect? = null
        capture.onScrollCaptureImageRequest(session(), CancellationSignal(), Rect(0, 0, frame.width, 100)) { rows = it }
        settle()
        assertTrue(rows!!.isEmpty)
        assertEquals(emptyList<String>(), web(incognito).evaluated)
        assertTrue("the regular page is put back", web(regular).evaluated.any { it.startsWith(PageScrollScripts.DROP.substringBefore("'ARDIA_CAPTURE_KEY'")) })
    }

    @Test
    fun aCoveredPageAndOneThatIsNotOnTheWebAreNotOffered() {
        show(page("regular", isPrivate = false))
        frame.uncovered = false
        assertFalse(offered())
        frame.uncovered = true
        assertTrue(offered())
        show(page("start", isPrivate = false, url = "ardia://start"))
        assertFalse(offered())
    }

    @Test
    fun thePagesBottomBarIsNotMeasuredAgainUntilTheCaptureEnds() {
        val regular = page("regular", isPrivate = false)
        show(regular)
        val capture = callback()
        capture.onScrollCaptureStart(session(), CancellationSignal()) {}
        settle()
        val looks = { web(regular).evaluated.count { it.startsWith(engine.scripts.pageLook) } }
        val before = looks()
        regular.setFooterClearance(80f)
        regular.pageFinished(web(regular), "https://example.com/")
        settle()
        assertEquals(before, looks())
        assertNull(regular.state.value.faviconUrl)
        capture.onScrollCaptureEnd {}
        settle()
        assertEquals(before + 1, looks())
        assertEquals("the look of a page that finished meanwhile is read in full", "https://example.com/favicon.ico", regular.state.value.faviconUrl)
    }
}
