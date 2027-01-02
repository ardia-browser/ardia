package com.ardia.browser

import android.app.Application
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.ApplicationInfo
import android.content.pm.ResolveInfo
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "en-rUS")
class ExternalAppPromptTest {
    private val app: Application = RuntimeEnvironment.getApplication()
    private val page = WebViewPage("tab", false, DevelopmentWebViewEngine(app), PageSetup.fresh("https://example.test/", VisitKind.Typed), null)
    private val target = "com.example.reader"
    private val url = "intent://title#Intent;scheme=reader;package=$target;end"

    @After
    fun close() = page.discard()

    private fun register(link: String, label: String = "Example Reader", configure: ActivityInfo.() -> Unit = {}) {
        val intent = checkNotNull(ExternalLauncher.intentFor(link))
        val activity = ActivityInfo().apply {
            packageName = intent.`package` ?: target
            name = "ViewTitle"
            exported = true
            applicationInfo = ApplicationInfo().apply {
                packageName = intent.`package` ?: target
                nonLocalizedLabel = label
                flags = ApplicationInfo.FLAG_INSTALLED
            }
            configure()
        }
        val resolved = ResolveInfo().apply {
            activityInfo = activity
            isDefault = true
            nonLocalizedLabel = "Activity label"
        }
        shadowOf(app.packageManager).addResolveInfoForIntentNoDefaults(intent, resolved)
    }

    private fun ask(link: String): PageRequest {
        page.askToOpenExternal(link, ExternalLinks.route(link) as LinkRoute.External)
        return checkNotNull(page.request.value)
    }

    @Test
    fun unscopedAndUnresolvedLinksAskWithoutNamingAnApp() {
        register("reader://title")
        for (link in listOf("reader://title", url)) {
            val request = ask(link)
            assertEquals("Open in another app?", request.title(app))
            request.dismiss()
            assertNull(page.request.value)
            assertNull(shadowOf(app).nextStartedActivity)
        }
    }

    @Test
    fun onlyTheExactPackageScopedLinkNamesTheAppAndWaitsForAcceptance() {
        register(url, "  Example Reader  ")
        assertEquals("Open in another app?", ask(url.replace("title", "other")).title(app))
        val request = ask(url)
        assertEquals("Open in “Example Reader”?", request.title(app))
        assertNull(shadowOf(app).nextStartedActivity)
        request.answer(PageRequest.Answer.Accepted)
        val launched = checkNotNull(shadowOf(app).nextStartedActivity)
        assertEquals(target, launched.`package`)
        assertEquals("reader://title", launched.dataString)
        assertTrue(launched.hasCategory(Intent.CATEGORY_BROWSABLE))
    }

    @Test
    fun aKnownCategoryKeepsItsName() {
        val maps = url.replace("scheme=reader", "scheme=geo")
        register(maps)
        assertEquals("Open in “Maps”?", ask(maps).title(app))
    }

    @Test
    fun ineligibleHandlersDoNotSupplyNames() {
        val own = url.replace(target, app.packageName)
        register(own)
        assertEquals("Open in another app?", ask(own).title(app))
        val handlers = listOf<ActivityInfo.() -> Unit>(
            { exported = false },
            { enabled = false },
            { applicationInfo.enabled = false },
            { permission = "com.example.PRIVATE" },
            { applicationInfo.permission = "com.example.PRIVATE" },
            {
                packageName = "com.other.app"
                applicationInfo.packageName = packageName
            },
        )
        handlers.forEachIndexed { index, configure ->
            val link = url.replace("title", "handler$index")
            register(link, configure = configure)
            assertEquals(link, "Open in another app?", ask(link).title(app))
        }
    }

    @Test
    fun unsuitableLabelsKeepTheGenericTitle() {
        val labels = listOf(" ", target, "A".repeat(81), "Example\nReader", "Example\u202eReader", "Example\uDB40\uDC61Reader")
        labels.forEachIndexed { index, label ->
            val link = url.replace("title", "label$index")
            register(link, label)
            assertEquals(link, "Open in another app?", ask(link).title(app))
        }
    }
}
