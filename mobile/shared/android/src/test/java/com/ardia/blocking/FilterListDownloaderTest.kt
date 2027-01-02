package com.ardia.blocking

import android.app.Application
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.NetworkInfo
import java.io.File
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows.shadowOf
import org.robolectric.annotation.Config
import org.robolectric.shadows.ShadowNetworkCapabilities
import org.robolectric.shadows.ShadowNetworkInfo

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34], application = Application::class)
class FilterListDownloaderTest {
    @Test
    @Suppress("DEPRECATION")
    fun androidNetworkStatusReflectsConnectivityManagerState() {
        val app = RuntimeEnvironment.getApplication()
        val connectivity = app.getSystemService(ConnectivityManager::class.java)!!
        val shadow = shadowOf(connectivity)
        val status = AndroidNetworkStatus(app)
        val active = connectivity.activeNetwork!!

        shadow.setNetworkCapabilities(active, ShadowNetworkCapabilities.newInstance())
        assertFalse(status.isOnline)
        assertFalse(status.isExpensive)

        val internet = ShadowNetworkCapabilities.newInstance()
        shadowOf(internet).addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
        shadow.setNetworkCapabilities(active, internet)
        shadow.setActiveNetworkInfo(
            ShadowNetworkInfo.newInstance(
                NetworkInfo.DetailedState.CONNECTED,
                ConnectivityManager.TYPE_WIFI,
                0,
                true,
                NetworkInfo.State.CONNECTED,
            ),
        )
        assertTrue(status.isOnline)
        assertFalse(status.isExpensive)

        shadow.setActiveNetworkInfo(
            ShadowNetworkInfo.newInstance(
                NetworkInfo.DetailedState.CONNECTED,
                ConnectivityManager.TYPE_MOBILE,
                0,
                true,
                NetworkInfo.State.CONNECTED,
            ),
        )
        assertTrue(status.isOnline)
        assertTrue(status.isExpensive)

        shadow.clearAllNetworks()
        assertFalse(status.isOnline)
        assertFalse(status.isExpensive)
    }

    @Test
    fun httpDownloaderRejectsOfflineAndDisallowedExpensiveFetchesImmediately() = runBlocking {
        val offline = HttpFilterListDownloader(object : NetworkStatus {
            override val isOnline = false
            override val isExpensive = false
        })
        try {
            offline.fetch("https://lists.invalid/test.txt", etag = null, lastModified = null, allowExpensive = true)
            fail("expected NetworkUnavailableException")
        } catch (_: NetworkUnavailableException) {
        }

        val metered = HttpFilterListDownloader(object : NetworkStatus {
            override val isOnline = true
            override val isExpensive = true
        })
        try {
            metered.fetch("https://lists.invalid/test.txt", etag = null, lastModified = null, allowExpensive = false)
            fail("expected NetworkUnavailableException")
        } catch (_: NetworkUnavailableException) {
        }
    }

    @Test
    fun filterListsWithHttpDownloaderReportsOfflineAndKeepsLastUpdated() = runBlocking {
        val catalog = FilterListCatalog("test", listOf(Fixture.entry("good")))
        TempDirectory().use { directory ->
            val downloadedAt = 9_700_000L
            File(directory.file, "Lists").apply { mkdirs() }.resolve("good.txt").writeText("||ads.example^\n")
            File(directory.file, "filters.json").writeText(
                """{"lists":{"good":{"downloadedAt":$downloadedAt,"ruleCount":1,"skipped":0}}}""",
            )
            val downloader = HttpFilterListDownloader(object : NetworkStatus {
                override val isOnline = false
                override val isExpensive = false
            })
            val lists = FilterLists(
                directory.file,
                InMemoryBlockingStore(),
                downloader,
                languages = listOf("en-US"),
                isMobile = true,
                catalog = catalog,
            )
            assertFalse(lists.state.value.isOffline)
            assertEquals(downloadedAt, lists.state.value.lastUpdated)

            lists.updateNow()

            assertTrue(lists.state.value.isOffline)
            assertEquals(FilterListState.Offline, lists.list("good")!!.state)
            assertEquals(downloadedAt, lists.state.value.lastUpdated)
        }
    }
}
