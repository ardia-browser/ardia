package com.ardia.android.reading

import android.app.Application
import android.os.Looper
import android.view.View
import android.view.ViewGroup
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.text.selection.SelectionContainer
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.ui.Modifier
import androidx.compose.ui.node.RootForTest
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.semantics.SemanticsActions
import androidx.compose.ui.semantics.SemanticsNode
import androidx.compose.ui.semantics.SemanticsProperties
import androidx.compose.ui.semantics.getOrNull
import androidx.compose.ui.text.TextLayoutResult
import androidx.compose.ui.text.style.ResolvedTextDirection
import androidx.compose.ui.unit.LayoutDirection
import com.ardia.android.ui.ComposeFrames
import com.ardia.browser.ReadableContent
import java.time.Duration
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.Robolectric
import org.robolectric.RobolectricTestRunner
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.GraphicsMode

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
@GraphicsMode(GraphicsMode.Mode.NATIVE)
class ReadingDirectionTest {
    @get:Rule
    val frames = ComposeFrames()

    private val controller = Robolectric.buildActivity(ComponentActivity::class.java).setup()

    private val hebrew = "שלום לכולם"
    private val hebrewAfterEnglish = "iPhone טלפון חכם"
    private val arabic = "مرحبا بالجميع"
    private val persian = "سلام دنیا"
    private val urdu = "سلام دنیا پاکستان"
    private val english = "Hello everyone"

    private class Shown(val layout: TextLayoutResult, val left: Float, val right: Float)

    @After
    fun closeTheActivity() {
        controller.pause().stop().destroy()
        shadowOf(Looper.getMainLooper()).idle()
    }

    private fun show(phone: LayoutDirection = LayoutDirection.Ltr, content: @Composable () -> Unit): Map<String, Shown> {
        controller.get().setContent { CompositionLocalProvider(LocalLayoutDirection provides phone, content = content) }
        shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(200))
        val view: View = controller.get().findViewById<ViewGroup>(android.R.id.content).getChildAt(0).let { (it as ViewGroup).getChildAt(0) }
        val shown = mutableMapOf<String, Shown>()
        fun visit(node: SemanticsNode) {
            val text = node.config.getOrNull(SemanticsProperties.Text)?.joinToString("") { it.text }
            val read = node.config.getOrNull(SemanticsActions.GetTextLayoutResult)?.action
            if (text != null && read != null) {
                val layout = mutableListOf<TextLayoutResult>().also { read(it) }.single()
                val start = node.positionInRoot.x
                shown[text] = Shown(layout, start + layout.getLineLeft(0), start + layout.getLineRight(0))
            }
            node.children.forEach(::visit)
        }
        visit((view as RootForTest).semanticsOwner.unmergedRootSemanticsNode)
        return shown
    }

    private fun article(title: String, vararg paragraphs: String) = ReadableContent(
        url = "https://news.example/a",
        title = title,
        siteName = "News",
        byline = null,
        excerpt = null,
        leadImage = null,
        language = null,
        paragraphs = paragraphs.toList(),
        html = "",
        wordCount = 1_150,
        isArticle = true,
    )

    private fun reader(content: ReadableContent, phone: LayoutDirection = LayoutDirection.Ltr) = show(phone) {
        Article(content, fallbackTitle = "", look = ReaderLook(ReaderLook.DEFAULT_STEP, serif = true, theme = null), ink = ReaderInk.light)
    }

    private fun assertOnTheRight(shown: Shown?, edge: Float) {
        checkNotNull(shown)
        assertEquals(ResolvedTextDirection.Rtl, shown.layout.getParagraphDirection(0))
        assertEquals(edge, shown.right, 1f)
        assertTrue(shown.left > 100f)
    }

    private fun assertOnTheLeft(shown: Shown?, edge: Float) {
        checkNotNull(shown)
        assertEquals(ResolvedTextDirection.Ltr, shown.layout.getParagraphDirection(0))
        assertEquals(edge, shown.left, 1f)
    }

    private val side get() = 24f * controller.get().resources.displayMetrics.density
    private val far get() = controller.get().resources.displayMetrics.widthPixels - side

    @Test
    fun theScriptMostOfTheTextUsesDecides() {
        assertEquals(LayoutDirection.Rtl, ReadingDirection.of(listOf(hebrew)))
        assertEquals(LayoutDirection.Rtl, ReadingDirection.of(listOf(arabic)))
        assertEquals(LayoutDirection.Rtl, ReadingDirection.of(listOf(persian)))
        assertEquals(LayoutDirection.Rtl, ReadingDirection.of(listOf(urdu)))
        assertEquals(LayoutDirection.Rtl, ReadingDirection.of(listOf(hebrewAfterEnglish)))
        assertEquals(LayoutDirection.Ltr, ReadingDirection.of(listOf(english)))
        assertEquals(LayoutDirection.Ltr, ReadingDirection.of(listOf("$english, or שלום")))
        assertEquals(LayoutDirection.Rtl, ReadingDirection.of(listOf(english, hebrew, arabic)))
        assertEquals(LayoutDirection.Rtl, ReadingDirection.of(listOf("ab של")))
        assertEquals(LayoutDirection.Rtl, ReadingDirection.of(listOf("$hebrew १२३४५")))
        assertEquals(LayoutDirection.Rtl, ReadingDirection.of(listOf("$hebrew \u200E\u200E\u200E\u200E\u200E\u200E\u200E\u200E\u200E\u200E")))
        assertEquals(LayoutDirection.Ltr, ReadingDirection.of(listOf("$english \u200F\u200F\u200F\u200F\u200F\u200F\u200F\u200F\u200F\u200F\u200F\u200F\u200F\u200F\u200F")))
        assertNull(ReadingDirection.of(listOf("१२३४५", "\u200E\u200F")))
        assertNull(ReadingDirection.of(listOf("2027 – 50%", "")))
        assertNull(ReadingDirection.of(emptyList()))
    }

    @Test
    fun aRightToLeftArticleStartsOnTheRight() {
        val shown = reader(article("חדשות היום", hebrew, hebrewAfterEnglish, arabic, "2027"))
        for (text in listOf("חדשות היום", hebrew, hebrewAfterEnglish, arabic, "2027")) assertOnTheRight(shown[text], far)
        assertEquals(far, checkNotNull(shown["News"]).right, 1f)
        val minutes = checkNotNull(shown["5 min read"])
        assertEquals(far, minutes.right, 1f)
        assertEquals(ResolvedTextDirection.Ltr, minutes.layout.getParagraphDirection(0))
    }

    @Test
    fun anEnglishArticleStaysOnTheLeftWhateverThePhonesLanguage() {
        for (phone in LayoutDirection.entries) {
            val shown = reader(article("Today", english, "$english again"), phone)
            for (text in listOf("News", "Today", "5 min read", english, "$english again")) assertOnTheLeft(shown[text], side)
        }
    }

    @Test
    fun eachParagraphOfAMixedArticleKeepsItsOwnSide() {
        val shown = reader(article("Today", english, hebrew, "$english again"))
        assertOnTheLeft(shown[english], side)
        assertOnTheRight(shown[hebrew], far)
    }

    @Test
    fun aRightToLeftSummaryStartsOnTheRight() {
        val shown = show { AnswerBlocks("$hebrew\n\n- $arabic\n\n$english") }
        val width = far + side
        assertOnTheRight(shown[hebrew], width)
        assertOnTheLeft(shown[english], 0f)
        assertTrue(checkNotNull(shown["•"]).left > checkNotNull(shown[arabic]).right)
    }

    @Test
    fun aSummarysTitleStartsOnItsOwnSide() = assertEachLineKeepsItsSide { SummaryTitle(it, Modifier.fillMaxWidth()) }

    @Test
    fun aBlankSummaryTitleFollowsThePhonesSide() {
        val ltr = show(LayoutDirection.Ltr) { SelectionContainer { SummaryTitle("", Modifier.fillMaxWidth()) } }
        assertOnTheLeft(ltr["Summary"], 0f)
        val rtl = show(LayoutDirection.Rtl) { SelectionContainer { SummaryTitle("", Modifier.fillMaxWidth()) } }
        val shown = checkNotNull(rtl["Summary"])
        assertEquals(far + side, shown.right, 1f)
        assertTrue(shown.left > 100f)
    }

    @Test
    fun aBrowseForMeQuestionStartsOnItsOwnSide() = assertEachLineKeepsItsSide { Question(it) }

    private fun assertEachLineKeepsItsSide(line: @Composable (String) -> Unit) {
        for (phone in LayoutDirection.entries) {
            for (text in listOf(hebrew, arabic, hebrewAfterEnglish)) assertOnTheRight(show(phone) { SelectionContainer { line(text) } }[text], far + side)
            assertOnTheLeft(show(phone) { SelectionContainer { line(english) } }[english], 0f)
        }
    }
}
