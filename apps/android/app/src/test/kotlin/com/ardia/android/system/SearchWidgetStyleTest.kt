package com.ardia.android.system

import androidx.compose.ui.graphics.Color
import com.ardia.design.ColorMath
import java.io.File
import javax.xml.parsers.DocumentBuilderFactory
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.test.runTest
import org.w3c.dom.Element
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder

class SearchWidgetStyleTest {
    @get:Rule
    val directory = TemporaryFolder()

    private val file get() = File(directory.root, "search-widgets.json")

    @Test
    fun `worker retries inconclusive lookups but finishes confirmed removals and successful publications`() = runTest {
        assertEquals(false, recoverSearchWidget({ error("service unavailable") }) { error("unknown provider") })
        assertTrue(recoverSearchWidget({ false }) { error("removed") })
        for (published in listOf(false, true)) {
            assertEquals(published, recoverSearchWidget({ true }) { published })
        }
        val cancelled = CancellationException("cancelled")
        val thrown = runCatching { recoverSearchWidget({ throw cancelled }) { error("cancelled") } }.exceptionOrNull()
        assertTrue(thrown === cancelled)
    }

    @Test
    fun `per-widget styles and recovery tokens survive a process restart independently`() {
        for (mask in 0..3) {
            file.delete()
            val prefs = WidgetRecords(file)
            for (id in 1..2) {
                SearchWidgetStyleStore.update(prefs, id, { true }) { it.copy(transparency = 10 * id) }
                if (mask and id != 0) {
                    SearchWidgetStyleStore.recordFallback(prefs, id, "attempt$id") { true }
                } else {
                    assertTrue(SearchWidgetStyleStore.submit(prefs, id, SearchWidgetStyleStore.snapshot(prefs, id)) {})
                }
            }
            val restored = WidgetRecords(file)
            assertEquals((1..2).filter { mask and it != 0 }.toSet(), SearchWidgetStyleStore.recoveryIds(restored))
            for (id in 1..2) {
                assertEquals(SearchWidgetStyleStore.snapshot(prefs, id), SearchWidgetStyleStore.snapshot(restored, id))
                assertEquals(10 * id, SearchWidgetStyleStore.snapshot(restored, id).style.transparency)
            }
        }
    }

    @Test
    fun `a malformed widget file cannot prevent app startup`() {
        file.writeText("{")
        assertTrue(WidgetRecords(file).all.isEmpty())
    }

    @Test
    fun `an edit after deletion cannot recreate style or pending work`() {
        val prefs = WidgetRecords(file)
        val changed = SearchWidgetStyleStore.update(prefs, 7, { false }) { error("deleted") }
        assertEquals(SearchWidgetSaveResult.Unchanged, changed)
        assertTrue(prefs.all.isEmpty())
    }

    @Test
    fun `normal publication supersedes only the captured fallback token and rejects a token recorded mid-render`() {
        val prefs = WidgetRecords(file)
        val before = SearchWidgetStyleStore.snapshot(prefs, 7)
        SearchWidgetStyleStore.recordFallback(prefs, 7, "first") { true }
        assertEquals(false, SearchWidgetStyleStore.submit(prefs, 7, before) { error("stale") })
        val captured = SearchWidgetStyleStore.snapshot(prefs, 7)
        assertTrue(SearchWidgetStyleStore.submit(prefs, 7, captured) {})
        assertTrue(SearchWidgetStyleStore.recoveryIds(prefs).isEmpty())
        assertTrue(SearchWidgetStyleStore.submitFallback(prefs, 7, "first") { error("already recovered") })
        SearchWidgetStyleStore.recordFallback(prefs, 7, "second") { true }
        assertEquals(false, SearchWidgetStyleStore.submitFallback(prefs, 7, "first") { error("stale") })
        var published = false
        assertTrue(SearchWidgetStyleStore.submitFallback(prefs, 7, "second") { published = true; true })
        assertTrue(published)
    }

    @Test
    fun `a failed commit keeps the retry path open even when the same edit is repeated`() {
        val prefs = WidgetRecords(file)
        assertTrue(File(directory.root, "search-widgets.json.tmp").mkdir())
        val edit = { style: SearchWidgetStyle -> style.copy(transparency = 45) }
        assertEquals(SearchWidgetSaveResult.Failed, SearchWidgetStyleStore.update(prefs, 7, { true }, edit))
        assertEquals(45, SearchWidgetStyle.fromJson(prefs.all["widget_7"]).transparency)
        val draft = SearchWidgetStyleStore.snapshot(prefs, 7)
        assertEquals(false, SearchWidgetStyleStore.submit(prefs, 7, draft) { error("unsaved") })
        assertEquals(false, SearchWidgetStyleStore.ensureSaved(prefs, 7) { true })
        assertTrue(File(directory.root, "search-widgets.json.tmp").delete())
        assertTrue(SearchWidgetStyleStore.ensureSaved(prefs, 7) { true })
        assertEquals(SearchWidgetSaveResult.Unchanged, SearchWidgetStyleStore.update(prefs, 7, { true }, edit))
        assertTrue(File(directory.root, "search-widgets.json.tmp").mkdir())
        val second = { style: SearchWidgetStyle -> style.copy(transparency = 60) }
        assertEquals(SearchWidgetSaveResult.Failed, SearchWidgetStyleStore.update(prefs, 7, { true }, second))
        assertTrue(File(directory.root, "search-widgets.json.tmp").delete())
        assertEquals(SearchWidgetSaveResult.Saved, SearchWidgetStyleStore.update(prefs, 7, { true }, second))
        assertEquals(SearchWidgetSaveResult.Unchanged, SearchWidgetStyleStore.update(prefs, 7, { true }, second))
    }

    @Test
    fun `system color resources apply to system theme on api 31 and above`() {
        val opaqueSystem = SearchWidgetStyle(theme = SearchWidgetTheme.System, transparency = 0)
        val translucentSystem = SearchWidgetStyle(theme = SearchWidgetTheme.System, transparency = 25)
        val light = SearchWidgetStyle(theme = SearchWidgetTheme.Light, transparency = 0)
        assertEquals(false, WidgetColors.usesSystemInk(opaqueSystem, 30))
        assertEquals(false, WidgetColors.usesSystemCapsule(opaqueSystem, 30))
        assertTrue(WidgetColors.usesSystemInk(opaqueSystem, 31))
        assertTrue(WidgetColors.usesSystemCapsule(opaqueSystem, 31))
        assertTrue(WidgetColors.usesSystemInk(translucentSystem, 31))
        assertEquals(false, WidgetColors.usesSystemCapsule(translucentSystem, 31))
        assertEquals(false, WidgetColors.usesSystemInk(light, 31))
        assertEquals(false, WidgetColors.usesSystemCapsule(light, 31))
    }

    @Test
    fun `a deleted widget cannot acquire a fallback record`() {
        val prefs = WidgetRecords(file)
        assertEquals(false, SearchWidgetStyleStore.recordFallback(prefs, 7, "attempt") { false })
        assertTrue(SearchWidgetStyleStore.recoveryIds(prefs).isEmpty())
        assertTrue(!file.exists())
    }

    @Test
    fun `basic layout waits for confirmed recovery work and must submit successfully`() = runTest {
        assertEquals(false, deferWidgetPlacement({ true }, { false }) { error("unscheduled") })
        assertEquals(false, deferWidgetPlacement({ true }, { true }) { false })
        assertTrue(deferWidgetPlacement({ true }, { true }) { true })
    }

    @Test
    fun `keeping a widget requires a saved recovery record and confirmed work`() = runTest {
        assertEquals(false, deferWidgetPlacement({ false }, { error("missing recovery record") }))
        assertEquals(false, deferWidgetPlacement({ true }, { false }))
        assertTrue(deferWidgetPlacement({ true }, { true }))
    }

    @Test
    fun `fallback recovery survives failed publication without any appearance edits`() {
        val prefs = WidgetRecords(file)
        val before = SearchWidgetStyleStore.snapshot(prefs, 7)
        assertTrue(SearchWidgetStyleStore.recordFallback(prefs, 7, "attempt") { true })
        SearchWidgetStyleStore.initialize(prefs, 7)
        val current = SearchWidgetStyleStore.snapshot(prefs, 7)
        assertEquals(null, current.version)
        assertEquals(false, SearchWidgetStyleStore.submit(prefs, 7, before) { error("stale") })
        assertTrue(runCatching { SearchWidgetStyleStore.submit(prefs, 7, current) { error("failed") } }.isFailure)
        assertEquals(setOf(7), SearchWidgetStyleStore.recoveryIds(prefs))
        assertTrue(SearchWidgetStyleStore.submit(prefs, 7, current) {})
        assertTrue(SearchWidgetStyleStore.recoveryIds(prefs).isEmpty())
    }

    @Test
    fun `a fallback and a later edit need only one recovery request`() {
        val prefs = WidgetRecords(file)
        SearchWidgetStyleStore.recordFallback(prefs, 7, "attempt") { true }
        SearchWidgetStyleStore.update(prefs, 7, { true }) { it.copy(transparency = 45) }
        assertEquals(setOf(7), SearchWidgetStyleStore.recoveryIds(prefs))
        assertTrue(SearchWidgetStyleStore.submit(prefs, 7, SearchWidgetStyleStore.snapshot(prefs, 7)) {})
        assertTrue(SearchWidgetStyleStore.recoveryIds(prefs).isEmpty())
    }

    @Test
    fun `an older publication cannot acknowledge a newer pending edit`() {
        val prefs = WidgetRecords(file)
        val old = SearchWidgetStyle(transparency = 12)
        val latest = old.copy(transparency = 81)
        SearchWidgetStyleStore.update(prefs, 7, { true }) { old }
        val first = SearchWidgetStyleStore.snapshot(prefs, 7)
        SearchWidgetStyleStore.update(prefs, 7, { true }) { latest }
        val second = SearchWidgetStyleStore.snapshot(prefs, 7)
        SearchWidgetStyleStore.update(prefs, 7, { true }) { old }
        val current = SearchWidgetStyleStore.snapshot(prefs, 7)
        assertEquals(first.style, current.style)
        assertEquals(false, SearchWidgetStyleStore.submit(prefs, 7, first) { error("stale") })
        assertEquals(false, SearchWidgetStyleStore.submit(prefs, 7, second) { error("stale") })
        assertTrue(runCatching { SearchWidgetStyleStore.submit(prefs, 7, current) { error("failed") } }.isFailure)
        assertEquals(current, SearchWidgetStyleStore.snapshot(prefs, 7))
        var submitted = false
        assertTrue(SearchWidgetStyleStore.submit(prefs, 7, current) { submitted = true })
        assertTrue(submitted)
        assertEquals(null, SearchWidgetStyleStore.snapshot(prefs, 7).version)
    }

    @Test
    fun `interleaved color sliders keep the latest hue even through black`() {
        val prefs = WidgetRecords(file)
        val brighten = { style: SearchWidgetStyle -> style.withSliders(lightness = 0.5f) }
        SearchWidgetStyleStore.update(prefs, 7, { true }) { it.withSliders(lightness = 0f) }
        SearchWidgetStyleStore.update(prefs, 7, { true }) { it.withSliders(hue = 240f) }
        SearchWidgetStyleStore.update(prefs, 7, { true }, brighten)
        SearchWidgetStyleStore.update(prefs, 7, { true }) {
            assertEquals(WidgetHsl(240f, 0.5f), it.sliders)
            assertEquals(0xFF1313EC.toInt(), it.customColor)
            it
        }
    }

    @Test
    fun `legacy RGB colors initialize both sliders`() {
        val style = SearchWidgetStyle.fromJson("""{"color":255}""")
        assertEquals(WidgetHsl(240f, 0.5f), style.sliders)
    }

    @Test
    fun `late widget initialization cannot replace a saved edit`() {
        val prefs = WidgetRecords(file)
        SearchWidgetStyleStore.initialize(prefs, 7)
        SearchWidgetStyleStore.update(prefs, 7, { true }) { it.copy(transparency = 45) }
        SearchWidgetStyleStore.initialize(prefs, 7)
        val unchanged = SearchWidgetStyleStore.update(prefs, 7, { true }) {
            assertEquals(45, it.transparency)
            it
        }
        assertEquals(SearchWidgetSaveResult.Unchanged, unchanged)
        assertEquals(SearchWidgetStyleStore.snapshot(prefs, 7), SearchWidgetStyleStore.snapshot(WidgetRecords(file), 7))
    }

    @Test
    fun `interleaved editor changes preserve the other editors latest fields`() {
        val prefs = WidgetRecords(file)
        val changeTheme = { style: SearchWidgetStyle -> style.copy(theme = SearchWidgetTheme.Dark) }
        SearchWidgetStyleStore.update(prefs, 7, { true }) { it.copy(transparency = 45) }
        SearchWidgetStyleStore.update(prefs, 7, { true }, changeTheme)
        val unchanged = SearchWidgetStyleStore.update(prefs, 7, { true }) {
            assertEquals(SearchWidgetStyle(theme = SearchWidgetTheme.Dark, transparency = 45), it)
            it
        }
        assertEquals(SearchWidgetSaveResult.Unchanged, unchanged)
        assertEquals(SearchWidgetStyleStore.snapshot(prefs, 7), SearchWidgetStyleStore.snapshot(WidgetRecords(file), 7))
    }

    @Test
    fun `widget configuration is private to the Android mediated handoff`() {
        val xml = DocumentBuilderFactory.newInstance().newDocumentBuilder()
        val provider = xml.parse(File("src/main/res/xml/native_search_widget_info.xml")).documentElement
        val editor = provider.getAttribute("android:configure")
        val activities = xml.parse(File("src/main/AndroidManifest.xml")).getElementsByTagName("activity")
        val activity = (0 until activities.length).map { activities.item(it) as Element }.single {
            it.getAttribute("android:name") == editor.removePrefix("com.ardia.android")
        }
        assertEquals("false", activity.getAttribute("android:exported"))
        val actions = activity.getElementsByTagName("action")
        assertTrue((0 until actions.length).any {
            (actions.item(it) as Element).getAttribute("android:name") == "android.appwidget.action.APPWIDGET_CONFIGURE"
        })
        val features = provider.getAttribute("android:widgetFeatures").split("|")
        assertTrue("configuration_optional" in features)
        assertTrue("reconfigurable" in features)
    }

    @Test
    fun `placement requires a successful submission within two attempts`() = runTest {
        var attempts = 0
        assertTrue(submitWidgetUpdate { ++attempts == 1 })
        assertEquals(1, attempts)
        attempts = 0
        assertTrue(submitWidgetUpdate { ++attempts == 2 })
        assertEquals(2, attempts)
        attempts = 0
        assertEquals(false, submitWidgetUpdate { ++attempts > 2 })
        assertEquals(2, attempts)
    }

    @Test
    fun `a late basic layout cannot replace a recovered widget or a newer attempt`() {
        val prefs = WidgetRecords(file)
        SearchWidgetStyleStore.recordFallback(prefs, 7, "first") { true }
        SearchWidgetStyleStore.recordFallback(prefs, 7, "second") { true }
        assertEquals(false, SearchWidgetStyleStore.submitFallback(prefs, 7, "first") { error("superseded") })
        val current = SearchWidgetStyleStore.snapshot(prefs, 7)
        assertTrue(SearchWidgetStyleStore.submit(prefs, 7, current) {})
        assertTrue(SearchWidgetStyleStore.submitFallback(prefs, 7, "second") { error("already recovered") })
    }

    @Test
    fun `a basic layout submitted first retains recovery until the normal view publishes`() {
        val prefs = WidgetRecords(file)
        SearchWidgetStyleStore.recordFallback(prefs, 7, "attempt") { true }
        assertTrue(SearchWidgetStyleStore.submitFallback(prefs, 7, "attempt") { true })
        assertEquals(setOf(7), SearchWidgetStyleStore.recoveryIds(prefs))
        assertTrue(SearchWidgetStyleStore.submit(prefs, 7, SearchWidgetStyleStore.snapshot(prefs, 7)) {})
        assertTrue(SearchWidgetStyleStore.recoveryIds(prefs).isEmpty())
    }

    @Test
    fun `custom ink maximizes contrast on default blue and extreme colors`() {
        val blue = WidgetColors.custom(SearchWidgetStyle.DEFAULT_CUSTOM_COLOR).day
        val dark = WidgetColors.INK_ON_LIGHT.copy(alpha = 1f)
        assertEquals(dark, blue.ink)
        assertTrue(ColorMath.contrast(blue.capsule, blue.ink) >= 4.5)
        assertEquals(Color.White, WidgetColors.custom(0).night.ink)
        assertEquals(dark, WidgetColors.custom(-1).day.ink)
    }

    @Test
    fun `mid red uses black when both preferred inks fall below AA`() {
        val red = WidgetColors.custom(0xFFED1D1D.toInt()).day
        assertEquals(Color.Black, red.ink)
        assertTrue(ColorMath.contrast(red.capsule, red.ink) >= 4.5)
    }

    @Test
    fun `saved options round trip`() {
        val style = SearchWidgetStyle(
            icon = SearchWidgetIcon.Plum,
            iconStyle = SearchWidgetIconStyle.Paint,
            theme = SearchWidgetTheme.Custom,
            customColor = 0xFF112233.toInt(),
            transparency = 42,
        )
        assertEquals(style, SearchWidgetStyle.fromJson(style.toJson()))
    }

    @Test
    fun `unknown and out of range options use safe fallbacks`() {
        val parsed = SearchWidgetStyle.fromJson("""{"icon":"missing","iconStyle":"missing","theme":"missing","transparency":300}""")
        assertEquals(SearchWidgetIcon.Default, parsed.icon)
        assertEquals(SearchWidgetIconStyle.Minimal, parsed.iconStyle)
        assertEquals(SearchWidgetTheme.System, parsed.theme)
        assertEquals(SearchWidgetStyle.DEFAULT_CUSTOM_COLOR, parsed.customColor)
        assertEquals(100, parsed.transparency)
    }

    @Test
    fun `legacy icon keys fall back to the default app icon`() {
        listOf("ardia", "search", "globe", "incognito").forEach { key ->
            assertEquals(SearchWidgetIcon.Default, SearchWidgetIcon.fromKey(key))
        }
    }

    @Test
    fun `legacy background settings preserve the selected glyph`() {
        val parsed = SearchWidgetStyle.fromJson("""{"icon":"noir","iconStyle":"paint","iconBackground":false}""")
        assertEquals(SearchWidgetIcon.Noir, parsed.icon)
        assertEquals(SearchWidgetIconStyle.Paint, parsed.iconStyle)
    }

    @Test
    fun `device colors move to system and monochrome is the initial icon`() {
        assertEquals(SearchWidgetTheme.System, SearchWidgetStyle.fromJson("""{"theme":"device"}""").theme)
        assertEquals(SearchWidgetIcon.Monochrome, SearchWidgetStyle().icon)
    }

    @Test
    fun `normalization makes custom colors opaque and clamps transparency`() {
        val parsed = SearchWidgetStyle.fromJson("""{"color":1122867,"transparency":-5}""")
        assertEquals(0xFF112233.toInt(), parsed.customColor)
        assertEquals(0, parsed.transparency)
    }

    @Test
    fun `missing or malformed json uses the default style`() {
        assertEquals(SearchWidgetTheme.System, SearchWidgetStyle.fromJson(null).theme)
        assertEquals(SearchWidgetStyle(), SearchWidgetStyle.fromJson(null))
        assertEquals(SearchWidgetStyle(), SearchWidgetStyle.fromJson("not json"))
    }

    @Test
    fun `every icon style and theme resolves by key`() {
        SearchWidgetIcon.entries.forEach { assertEquals(it, SearchWidgetIcon.fromKey(it.key)) }
        SearchWidgetIconStyle.entries.forEach { assertEquals(it, SearchWidgetIconStyle.fromKey(it.key)) }
        SearchWidgetTheme.entries.forEach { assertEquals(it, SearchWidgetTheme.fromKey(it.key)) }
    }
}
