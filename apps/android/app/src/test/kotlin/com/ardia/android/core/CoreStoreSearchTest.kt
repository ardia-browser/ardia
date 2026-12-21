package com.ardia.android.core

import com.ardia.mobile.Core
import com.ardia.mobile.CoreConfig
import com.ardia.mobile.NavigationCommit
import com.ardia.mobile.OpenRequest
import com.ardia.mobile.RemoteSuggestions
import com.ardia.mobile.SettingKey
import com.ardia.mobile.SettingValue
import com.ardia.mobile.SuggestOptions
import com.ardia.mobile.Suggestion
import com.ardia.mobile.TabAction
import com.ardia.mobile.TabOrigin
import com.ardia.mobile.Transition
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.asCoroutineDispatcher
import kotlinx.coroutines.cancel
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.test.resetMain
import kotlinx.coroutines.test.setMain
import kotlinx.coroutines.withTimeout
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File
import java.util.concurrent.Executors

@OptIn(ExperimentalCoroutinesApi::class)
class CoreStoreSearchTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val main = Executors.newSingleThreadExecutor().asCoroutineDispatcher()

    @Before
    fun useMain() {
        Dispatchers.setMain(main)
    }

    @After
    fun releaseMain() {
        Dispatchers.resetMain()
        main.close()
    }

    private fun config(dir: File) = CoreConfig(
        dataDir = File(dir, "core").absolutePath,
        appGroupDir = File(dir, "group").apply { mkdirs() }.absolutePath,
        legacyExpoDb = null,
        workerThreads = 2u,
        checkIntegrity = true,
    )

    private fun open(url: String) = TabAction.Open(
        OpenRequest(
            url = url,
            title = null,
            origin = TabOrigin.TYPED,
            isPrivate = false,
            after = null,
            selecting = true,
            spaceId = null,
            received = null,
            pinnedKey = null,
        ),
    )

    @Test
    fun switchToOpenTabsDefaultsTrueAndDisablingKeepsOpenTabBelowDefaultRow() = runBlocking {
        val now = System.currentTimeMillis()
        val core = Core.open(config(folder.root))
        val scope = CoroutineScope(SupervisorJob())
        val store = CoreStore(core, scope, ExpoUpgradeReport(ExpoDatabase.NoExpoData, 0, 0))
        store.start()
        assertTrue(store.flag(SettingKey.SWITCH_TO_OPEN_TABS, true))

        val swiftTab = checkNotNull(store.apply(open("https://swift.org/"))?.opened).id
        store.tabs.commitNavigation(
            NavigationCommit(swiftTab, 1uL, "https://swift.org/", "Swift", null, Transition.TYPED, canGoBack = false, canGoForward = false, committedMs = now),
        )
        val otherTab = checkNotNull(store.apply(open("https://example.org/"))?.opened).id
        val options = SuggestOptions(8u, now + 10L, otherTab, "https://example.org/", false, RemoteSuggestions(emptyList(), emptyList()))

        val defaultOn = store.suggest("swif", options)
        val firstOn = defaultOn.items.firstOrNull() as? Suggestion.Page
        assertEquals(swiftTab, firstOn?.tabId)

        store.setFlag(SettingKey.SWITCH_TO_OPEN_TABS, false)
        assertFalse(store.flag(SettingKey.SWITCH_TO_OPEN_TABS, true))
        val toggledOff = store.suggest("swif", options)
        assertNull((toggledOff.items.firstOrNull() as? Suggestion.Page)?.tabId)
        assertTrue(toggledOff.items.drop(1).any { it is Suggestion.Page && it.tabId == swiftTab })

        core.shutdown()
        scope.cancel()

        val reopenedCore = Core.open(config(folder.root))
        val reopenedScope = CoroutineScope(SupervisorJob())
        val reopened = CoreStore(reopenedCore, reopenedScope, ExpoUpgradeReport(ExpoDatabase.NoExpoData, 0, 0))
        reopened.start()
        assertFalse(reopened.flag(SettingKey.SWITCH_TO_OPEN_TABS, true))
        val persistedOff = reopened.suggest("swif", options)
        assertNull((persistedOff.items.firstOrNull() as? Suggestion.Page)?.tabId)
        assertTrue(persistedOff.items.drop(1).any { it is Suggestion.Page && it.tabId == swiftTab })

        reopenedCore.settings().set(SettingKey.SWITCH_TO_OPEN_TABS, SettingValue.Bool(true))
        withTimeout(10_000) {
            reopened.settingValues.first { (it[SettingKey.SWITCH_TO_OPEN_TABS] as? SettingValue.Bool)?.v1 == true }
        }
        val externalOn = reopened.suggest("swif", options)
        assertEquals(swiftTab, (externalOn.items.firstOrNull() as? Suggestion.Page)?.tabId)

        reopenedCore.shutdown()
        reopenedScope.cancel()
    }
}
