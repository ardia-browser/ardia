package com.ardia.browser

import android.content.Context
import android.content.Intent
import android.content.pm.ActivityInfo
import android.content.pm.ApplicationInfo
import android.content.pm.ResolveInfo
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], qualifiers = "en-rUS")
class ExternalAppPromptTest {
    private val context: Context get() = RuntimeEnvironment.getApplication()
    private val target = "com.example.reader"
    private val url = "intent://title#Intent;scheme=reader;package=$target;end"

    private fun register(intent: Intent, packageName: String, label: String, isExported: Boolean = true) {
        val activity = ActivityInfo().apply {
            this.packageName = packageName
            name = "ViewTitle"
            exported = isExported
            enabled = true
            applicationInfo = ApplicationInfo().apply {
                this.packageName = packageName
                nonLocalizedLabel = label
                enabled = true
                flags = ApplicationInfo.FLAG_INSTALLED
            }
        }
        val resolved = ResolveInfo().apply {
            activityInfo = activity
            isDefault = true
            nonLocalizedLabel = "Activity label"
        }
        shadowOf(context.packageManager).addResolveInfoForIntentNoDefaults(intent, resolved)
    }

    private fun title(url: String): String {
        val intent = checkNotNull(ExternalLauncher.intentFor(url))
        val label = ExternalLauncher.promptAppName(context, intent)
        return PageRequest(PageRequest.Kind.OpenExternal(url, ExternalApp.Other, label), "example.test") {}.title(context)
    }

    @Test
    fun namesAnInstalledAppOnlyWhenItCanHandleThePackageScopedIntent() {
        val original = checkNotNull(ExternalLauncher.intentFor(url))
        register(original, target, "Example Reader")
        assertEquals("Open in “Example Reader”?", title(url))
        assertEquals("Open in another app?", title("intent://different#Intent;scheme=reader;package=$target;end"))
    }

    @Test
    fun unscopedOrUnresolvedLinksKeepTheGenericPrompt() {
        val unscoped = "reader://title"
        register(checkNotNull(ExternalLauncher.intentFor(unscoped)), target, "Example Reader")
        assertEquals("Open in another app?", title(unscoped))
        assertEquals("Open in another app?", title(url))
    }

    @Test
    fun doesNotNameArdiaOrExposeAnUnsuitableLabel() {
        val own = checkNotNull(ExternalLauncher.intentFor(url)).setPackage(context.packageName)
        register(own, context.packageName, "Ardia")
        assertNull(ExternalLauncher.promptAppName(context, own))

        val notExported = checkNotNull(ExternalLauncher.intentFor(url))
        register(notExported, target, "Example Reader", isExported = false)
        assertEquals("Open in another app?", title(url))

        val multiline = "intent://unsafe#Intent;scheme=reader;package=$target;end"
        register(checkNotNull(ExternalLauncher.intentFor(multiline)), target, "Example\nReader")
        assertEquals("Open in another app?", title(multiline))
    }
}
