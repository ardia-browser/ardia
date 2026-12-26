package com.ardia.android.browse

import android.content.Context
import android.os.Looper
import android.webkit.WebView
import androidx.webkit.WebViewFeature
import com.ardia.android.core.CoreStore
import com.ardia.android.core.ExpoDatabase
import com.ardia.android.core.ExpoUpgradeReport
import com.ardia.android.filtering.AndroidBlocking
import com.ardia.browser.DevelopmentWebViewEngine
import com.ardia.browser.PageSetup
import com.ardia.browser.VisitKind
import com.ardia.mobile.AutoArchiveInterval
import com.ardia.mobile.Core
import com.ardia.mobile.CoreConfig
import com.ardia.mobile.OpenRequest
import com.ardia.mobile.SettingKey
import com.ardia.mobile.SettingValue
import com.ardia.mobile.TabAction
import com.ardia.mobile.TabOrigin
import java.io.File
import java.util.concurrent.Executors
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.annotation.Implementation
import org.robolectric.annotation.Implements

@Implements(WebViewFeature::class)
class TypedTextShadowWebViewFeature {
    companion object {
        @JvmStatic
        @Implementation
        fun isFeatureSupported(feature: String): Boolean = false
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], shadows = [TypedTextShadowWebViewFeature::class])
class TypedTextTabProtectionTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val main = Executors.newSingleThreadExecutor().asCoroutineDispatcher()
    private val scope = CoroutineScope(SupervisorJob())
    private lateinit var context: Context
    private lateinit var core: Core
    private lateinit var store: CoreStore
    private lateinit var engine: DevelopmentWebViewEngine
    private lateinit var browser: Browser

    @Before
    fun setUp() = runBlocking {
        Dispatchers.setMain(main)
        context = RuntimeEnvironment.getApplication()
        core = Core.open(
            CoreConfig(
                dataDir = File(folder.root, "core").absolutePath,
                appGroupDir = File(folder.root, "group").apply { mkdirs() }.absolutePath,
                legacyExpoDb = null,
                workerThreads = 2u,
                checkIntegrity = true,
            ),
        )
        store = CoreStore(core, scope, ExpoUpgradeReport(ExpoDatabase.NoExpoData, 0, 0))
        engine = DevelopmentWebViewEngine(context, liveLimit = 3)
        val downloads = DownloadCenter(context, store, { engine }, scope)
        val pictures = TabPictures(context)
        val blocking = AndroidBlocking(context, store, scope)
        browser = Browser(context, store, engine, downloads, pictures, blocking, scope)
    }

    @After
    fun tearDown() = runBlocking {
        core.shutdown()
        scope.cancel()
        Dispatchers.resetMain()
        main.close()
    }

    private fun openTabAt(url: String, nowMs: Long): String {
        val request = OpenRequest(
            url = url,
            title = null,
            origin = TabOrigin.TYPED,
            isPrivate = false,
            after = null,
            selecting = true,
            spaceId = null,
            received = null,
            pinnedKey = null,
        )
        val id = checkNotNull(core.tabs().apply(TabAction.Open(request), nowMs).opened).id
        store.refreshTabs()
        engine.open(id, PageSetup.fresh(url, VisitKind.Typed))
        shadowOf(Looper.getMainLooper()).idle()
        return id
    }

    private fun setTypedText(pageId: String, dirty: Boolean, frame: Any) {
        val page = checkNotNull(engine.existing(pageId))
        val typedTextField = page.javaClass.getDeclaredField("typedText").apply { isAccessible = true }
        val tracker = typedTextField.get(page)!!
        val heard = tracker.javaClass.getMethod("heard", String::class.java, Any::class.java, Boolean::class.javaPrimitiveType)
        heard.invoke(tracker, if (dirty) "typedText:1" else "typedText:0", frame, true)
    }

    @Test
    fun autoArchiveAndDuplicateCleanupKeepTypedTextTabsOpenAndLoaded() {
        val frame = Any()
        val draftId = openTabAt("https://form.example/", 1L)
        assertTrue(checkNotNull(engine.existing(draftId)).state.value.isLive)
        setTypedText(draftId, true, frame)
        val duplicateCleanId = openTabAt("https://form.example/", 2L)
        val idleId = openTabAt("https://idle.example/", 3L)
        val selectedId = openTabAt("https://selected.example/", 4L)
        engine.show(selectedId)

        assertTrue(draftId in browser.tabsInUse())
        assertTrue(draftId in engine.inUse.ids)
        assertTrue(checkNotNull(engine.existing(draftId)).state.value.isLive)

        assertEquals(listOf(duplicateCleanId), browser.duplicateTabIds())
        assertEquals(listOf(duplicateCleanId), browser.closeDuplicateTabs())
        assertTrue(store.snapshot.value.open.any { it.id == draftId })

        store.set(SettingKey.AUTO_ARCHIVE_INTERVAL, SettingValue.Text("week"))
        val archiveChange = core.tabs().apply(
            TabAction.RunAutoArchive(AutoArchiveInterval.WEEK, browser.tabsInUse()),
            400L * 86_400_000L,
        )
        store.refreshTabs()
        assertEquals(listOf(idleId), archiveChange.endedPageIds)
        assertEquals(setOf(draftId, selectedId), store.snapshot.value.open.map { it.id }.toSet())

        val extra1 = openTabAt("https://extra1.example/", 5L)
        val extra2 = openTabAt("https://extra2.example/", 6L)
        val extra3 = openTabAt("https://extra3.example/", 7L)
        engine.show(extra3)
        assertTrue(checkNotNull(engine.existing(draftId)).state.value.isLive)
        engine.discardBackgroundPages()
        assertTrue(checkNotNull(engine.existing(draftId)).state.value.isLive)
        assertFalse(checkNotNull(engine.existing(extra1)).state.value.isLive)
        assertFalse(checkNotNull(engine.existing(extra2)).state.value.isLive)

        setTypedText(draftId, false, frame)
        assertFalse(draftId in browser.tabsInUse())
        engine.discardBackgroundPages()
        assertFalse(checkNotNull(engine.existing(draftId)).state.value.isLive)

        val secondArchive = core.tabs().apply(
            TabAction.RunAutoArchive(AutoArchiveInterval.WEEK, browser.tabsInUse()),
            400L * 86_400_000L,
        )
        store.refreshTabs()
        assertTrue(draftId in secondArchive.endedPageIds)
        assertFalse(store.snapshot.value.open.any { it.id == draftId })
    }

    @Test
    fun explicitUserCloseStillClosesATabWithTypedText() {
        val frame = Any()
        val draftId = openTabAt("https://draft.example/", 1L)
        val otherId = openTabAt("https://other.example/", 2L)
        val page = checkNotNull(engine.existing(draftId))
        val webField = page.javaClass.getDeclaredField("webView").apply { isAccessible = true }
        if (webField.get(page) == null) webField.set(page, WebView(context))

        setTypedText(draftId, true, frame)
        assertTrue(draftId in browser.tabsInUse())

        browser.closeTab(draftId)
        assertFalse(draftId in browser.tabsInUse())
        assertEquals(listOf(otherId), store.snapshot.value.open.map { it.id })
    }
}
