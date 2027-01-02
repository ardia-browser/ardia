package com.ardia.android.filtering

import android.app.Application
import android.net.ConnectivityManager
import com.ardia.android.core.CoreStore
import com.ardia.android.core.ExpoDatabase
import com.ardia.android.core.ExpoUpgradeReport
import com.ardia.android.ui.FilterListWords
import com.ardia.blocking.FilterListState
import com.ardia.blocking.NetworkStatus
import com.ardia.mobile.Core
import com.ardia.mobile.CoreConfig
import com.ardia.mobile.SettingKey
import java.io.File
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class AndroidBlockingOfflineTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val downloadedAt = 9_700_000L
    private val now = 10_000_000L
    private val relative: (Long, Long) -> String = { at, at2 -> "${(at2 - at) / 60_000} minutes ago" }

    @Test
    fun updateNowWhileAndroidIsOfflineShowsOfflineStatusWithLastUpdated() = runBlocking {
        val app = RuntimeEnvironment.getApplication()
        val connectivity = app.getSystemService(ConnectivityManager::class.java)!!
        shadowOf(connectivity).clearAllNetworks()
        verifyOfflineUpdate(app, network = null)
    }

    @Test
    fun updateNowWithInjectedOfflineNetworkShowsOfflineStatusWithLastUpdated() = runBlocking {
        val app = RuntimeEnvironment.getApplication()
        val offline = object : NetworkStatus {
            override val isOnline = false
            override val isExpensive = false
        }
        verifyOfflineUpdate(app, network = offline)
    }

    private suspend fun verifyOfflineUpdate(app: Application, network: NetworkStatus?) {
        val cache = File(app.cacheDir, "Blocking")
        cache.deleteRecursively()
        val filters = File(cache, "Filters")
        File(filters, "Lists").apply { mkdirs() }.resolve("easylist.txt").writeText("||ads.example^\n")
        File(filters, "filters.json").writeText(
            """{"lists":{"easylist":{"downloadedAt":$downloadedAt,"ruleCount":1,"skipped":0}}}""",
        )
        val group = folder.newFolder("group-${System.nanoTime()}").absolutePath
        val core = Core.open(CoreConfig(File(folder.root, "core-${System.nanoTime()}").absolutePath, group, null, 2u, true))
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Unconfined)
        try {
            val store = CoreStore(core, scope, ExpoUpgradeReport(ExpoDatabase.NoExpoData, 0, 0))
            store.setText(SettingKey.FILTER_SELECTION, """["easylist"]""")
            val blocking = if (network == null) {
                AndroidBlocking(app, store, scope)
            } else {
                AndroidBlocking(app, store, scope, network)
            }
            assertFalse(blocking.lists.state.value.isOffline)
            assertEquals(
                "Updated 5 minutes ago",
                FilterListWords.listsStatus(blocking.lists.state.value, blocking.lists.state.value.isUpdating, now, relative),
            )

            blocking.updateNow()

            val state = blocking.lists.state.value
            assertTrue(state.isOffline)
            assertEquals(FilterListState.Offline, blocking.lists.list("easylist")!!.state)
            assertEquals(downloadedAt, state.lastUpdated)
            assertEquals(
                "Offline · Updated 5 minutes ago",
                FilterListWords.listsStatus(state, state.isUpdating, now, relative),
            )
        } finally {
            scope.cancel()
            core.shutdown()
            cache.deleteRecursively()
        }
    }
}
