package com.ardia.android.ui

import android.app.Application
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.os.Looper
import android.view.KeyEvent
import android.view.View
import android.view.ViewGroup
import android.view.inputmethod.EditorInfo
import android.view.inputmethod.InputConnection
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshots.Snapshot
import androidx.compose.ui.Modifier
import androidx.compose.ui.platform.LocalSoftwareKeyboardController
import androidx.compose.ui.platform.SoftwareKeyboardController
import androidx.core.graphics.Insets
import androidx.core.view.ViewCompat
import androidx.core.view.WindowInsetsCompat
import com.ardia.browser.FindResult
import com.ardia.browser.Page
import java.io.File
import java.lang.reflect.Proxy
import java.time.Duration
import kotlinx.coroutines.flow.MutableStateFlow
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.ParameterizedRobolectricTestRunner
import org.robolectric.Robolectric
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(ParameterizedRobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class, qualifiers = "w400dp-h800dp-xhdpi")
class SearchBarsLeaveTest(private val bar: Bars) {
    enum class Bars { Find, Library }

    private enum class Step { Opens, Closes, KeyboardOpens, KeyboardLeaves }

    private val controller = Robolectric.buildActivity(ComponentActivity::class.java).setup()
    private val found = MutableStateFlow<FindResult?>(null)
    private val searched = mutableListOf<String>()
    private var nexts = 0
    private var open by mutableStateOf(false)
    private var query by mutableStateOf("")
    private var incognito by mutableStateOf(true)
    private var normalBar = false
    private val keyboardAsked = mutableListOf<String>()
    private val asked = object : SoftwareKeyboardController {
        override fun show() {
            keyboardAsked += "show"
        }

        override fun hide() {
            keyboardAsked += "hide"
        }
    }
    private val page = Proxy.newProxyInstance(Page::class.java.classLoader, arrayOf(Page::class.java)) { self, method, arguments ->
        when (method.name) {
            "getFind" -> found
            "isPrivate" -> true
            "find" -> {
                searched += arguments[0] as String
                found.value = FindResult(arguments[0] as String, -1, 0, false)
            }
            "findNext" -> nexts += 1
            "hashCode" -> 1
            "equals" -> self === arguments[0]
            else -> error("${method.name} isn't expected")
        }.takeUnless { method.returnType == Void.TYPE }
    } as Page
    private val content: View

    init {
        controller.get().setContent {
            CompositionLocalProvider(LocalSoftwareKeyboardController provides asked) {
                Column(Modifier.fillMaxSize()) {
                    when (bar) {
                        Bars.Find -> FindOr(page.takeIf { open }, onClose = {}) { NormalBar() }
                        Bars.Library -> Row(Modifier.fillMaxWidth()) {
                            SearchText(
                                search = if (open) TypedSearch(query, incognito, "Search History") else null,
                                modifier = if (open) Modifier.weight(1f) else Modifier,
                                focused = true,
                            ) {
                                searched += it
                                query = it
                            }
                            if (!open) NormalBar()
                        }
                    }
                }
            }
        }
        settle()
        content = controller.get().findViewById<ViewGroup>(android.R.id.content).getChildAt(0)
    }

    @Composable
    private fun NormalBar() {
        DisposableEffect(Unit) {
            normalBar = true
            onDispose { normalBar = false }
        }
    }

    @After
    fun closeTheActivity() {
        controller.pause().stop().destroy()
        shadowOf(Looper.getMainLooper()).idle()
    }

    private fun settle(millis: Long = 50) = shadowOf(Looper.getMainLooper()).idleFor(Duration.ofMillis(millis))

    private fun keyboard(height: Int) {
        val insets = WindowInsetsCompat.Builder()
            .setInsets(WindowInsetsCompat.Type.ime(), Insets.of(0, 0, 0, height))
            .setVisible(WindowInsetsCompat.Type.ime(), height > 0)
            .build()
        ViewCompat.dispatchApplyWindowInsets(content, insets)
        settle()
    }

    private fun take(step: Step) {
        when (step) {
            Step.Opens -> open = true
            Step.Closes -> Snapshot.withMutableSnapshot {
                found.value = null
                query = ""
                open = false
            }
            Step.KeyboardOpens -> keyboard(900)
            Step.KeyboardLeaves -> keyboard(0)
        }
        settle()
    }

    private val field get() = (content as ViewGroup).getChildAt(0)

    private fun hasAField() = field.onCheckIsTextEditor()

    private fun connect(info: EditorInfo = EditorInfo()): InputConnection = checkNotNull(field.onCreateInputConnection(info))

    private fun type(text: String) {
        connect().commitText(text, 1)
        settle()
    }

    private fun press(key: Int) {
        for (action in listOf(KeyEvent.ACTION_DOWN, KeyEvent.ACTION_UP)) content.dispatchKeyEvent(KeyEvent(action, key))
        settle()
    }

    private fun selectAll() {
        connect().setSelection(0, 100)
        settle()
    }

    private val clipboard = controller.get().getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager

    private fun copied() = clipboard.primaryClip?.getItemAt(0)?.text?.toString()

    private fun openWith(text: String) {
        take(Step.Opens)
        take(Step.KeyboardOpens)
        type(text)
        assertEquals(listOf(text), searched)
        assertFalse(normalBar)
    }

    @Test
    fun theKeyboardKeepsItsFieldUntilItHasGoneInAnyOrder() {
        val orders = (1..4).fold(listOf(emptyList<Step>())) { all, _ -> all.flatMap { order -> Step.entries.map { order + it } } }
        for (order in orders) {
            take(Step.Closes)
            take(Step.KeyboardLeaves)
            var up = false
            var held = false
            for (step in order) {
                take(step)
                if (step == Step.KeyboardOpens) up = true
                if (step == Step.KeyboardLeaves) up = false
                held = open || (held && up)
                assertEquals("$order at $step", held, hasAField())
                assertEquals("the bar changes back at once, $order at $step", !open, normalBar)
            }
        }
    }

    @Test
    fun whatIsTypedWhileItLeavesGoesNowhere() {
        openWith("private words")
        take(Step.Closes)
        assertTrue(hasAField())
        type("more")
        connect().performEditorAction(EditorInfo.IME_ACTION_SEARCH)
        settle()
        assertEquals(listOf("private words"), searched)
        assertEquals(0, nexts)
        assertEquals("", query)
    }

    @Test
    fun copyAndCutKeysCannotReachWhatIsLeaving() {
        openWith("private words")
        selectAll()
        press(KeyEvent.KEYCODE_COPY)
        assertEquals("the keys reach an open field", "private words", copied())
        clipboard.setPrimaryClip(ClipData.newPlainText("", "before"))
        selectAll()
        take(Step.Closes)
        assertTrue(hasAField())
        press(KeyEvent.KEYCODE_COPY)
        press(KeyEvent.KEYCODE_CUT)
        assertEquals("before", copied())
        assertEquals(listOf("private words"), searched)
    }

    @Test
    fun itStaysPrivateWhenIncognitoIsTurnedOffWhileItLeaves() {
        openWith("private words")
        take(Step.Closes)
        incognito = false
        settle()
        val info = EditorInfo()
        connect(info)
        assertNotEquals(0, info.imeOptions and EditorInfo.IME_FLAG_NO_PERSONALIZED_LEARNING)
    }

    @Test
    fun openingItAgainWhileItLeavesStartsEmpty() {
        openWith("first")
        assertEquals(listOf("show"), keyboardAsked)
        take(Step.Closes)
        assertEquals(listOf("show", "hide"), keyboardAsked)
        take(Step.Opens)
        assertEquals("the keyboard comes back", listOf("show", "hide", "show"), keyboardAsked)
        assertTrue(hasAField())
        type("second")
        assertEquals(listOf("first", "second"), searched)
    }

    @Test
    fun everySearchFieldIsKnownHere() {
        val ui = File("src/main/kotlin/com/ardia/android")
        val fields = ui.walkTopDown().filter { it.extension == "kt" && "BasicTextField(" in it.readText() }.map { it.name }.sorted().toList()
        assertEquals("Hold a search field with LeavesWithItsKeyboard, or use SearchText.", listOf("AddressField.kt", "BottomBar.kt", "PageLayer.kt", "SearchText.kt"), fields)
        val layer = ui.resolve("ui/PageLayer.kt").readText()
        assertEquals(listOf("LeavesWithItsKeyboard(finding, Modifier.fillMaxWidth()) { page, leaving -> FindBar(page, leaving, onClose) }"), layer.lines().filter { "FindBar(" in it && "fun FindBar(" !in it }.map { it.trim() })
        assertTrue("FindOr(page.takeIf { finding }, onClose = browser::endFind) {" in layer)
        assertEquals(2, Regex("""SearchText\(\n\s+search = if \(searching\) """).findAll(ui.resolve("ui/Library.kt").readText()).count())
    }

    companion object {
        @JvmStatic
        @ParameterizedRobolectricTestRunner.Parameters(name = "{0}")
        fun bars() = Bars.entries.map { arrayOf<Any>(it) }
    }
}
