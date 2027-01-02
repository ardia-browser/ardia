package com.ardia.blocking

import android.app.Application
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.NetworkInfo
import java.io.File
import java.io.IOException
import java.io.InputStream
import java.net.HttpURLConnection
import java.net.URL
import java.util.concurrent.atomic.AtomicInteger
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
    private class FakeHttpURLConnection(
        url: URL,
        private val status: Int,
        private val stream: InputStream,
    ) : HttpURLConnection(url) {
        var disconnected = false

        override fun connect() = Unit

        override fun disconnect() {
            disconnected = true
        }

        override fun usingProxy(): Boolean = false

        override fun getResponseCode(): Int = status

        override fun getInputStream(): InputStream = stream

        override fun getHeaderField(name: String?): String? = null
    }

    @Test
    @Suppress("DEPRECATION")
    fun androidNetworkStatusReflectsConnectivityManagerState() {
        val app = RuntimeEnvironment.getApplication()
        val connectivity = app.getSystemService(ConnectivityManager::class.java)!!
        val shadow = shadowOf(connectivity)
        val status = AndroidNetworkStatus(app)
        val initial = connectivity.activeNetwork!!

        shadow.setNetworkCapabilities(initial, ShadowNetworkCapabilities.newInstance())
        assertFalse(status.isOnline)
        assertFalse(status.isExpensive)

        val internet = ShadowNetworkCapabilities.newInstance()
        shadowOf(internet).addCapability(NetworkCapabilities.NET_CAPABILITY_INTERNET)
        shadow.setActiveNetworkInfo(
            ShadowNetworkInfo.newInstance(
                NetworkInfo.DetailedState.CONNECTED,
                ConnectivityManager.TYPE_WIFI,
                0,
                true,
                NetworkInfo.State.CONNECTED,
            ),
        )
        shadow.setNetworkCapabilities(connectivity.activeNetwork!!, internet)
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
        shadow.setNetworkCapabilities(connectivity.activeNetwork!!, internet)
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
        } catch (error: NetworkUnavailableException) {
            assertFalse(error is ExpensiveNetworkException)
        }

        val metered = HttpFilterListDownloader(object : NetworkStatus {
            override val isOnline = true
            override val isExpensive = true
        })
        try {
            metered.fetch("https://lists.invalid/test.txt", etag = null, lastModified = null, allowExpensive = false)
            fail("expected ExpensiveNetworkException")
        } catch (_: ExpensiveNetworkException) {
        }
    }

    @Test
    fun interruptedBodyReadMapsToOfflineOnlyWhenNetworkDropsAndPreservesTooLarge() = runBlocking {
        var online = true
        val status = object : NetworkStatus {
            override val isOnline: Boolean get() = online
            override val isExpensive = false
        }

        var droppedConnection: FakeHttpURLConnection? = null
        val droppingDownloader = HttpFilterListDownloader(status, 60_000) { url ->
            val stream = object : InputStream() {
                override fun read(): Int {
                    online = false
                    throw IOException("connection lost")
                }
            }
            FakeHttpURLConnection(url, 200, stream).also { droppedConnection = it }
        }
        try {
            droppingDownloader.fetch("https://lists.invalid/drop.txt", etag = null, lastModified = null, allowExpensive = true)
            fail("expected NetworkUnavailableException")
        } catch (error: NetworkUnavailableException) {
            assertFalse(error is ExpensiveNetworkException)
        }
        assertTrue(droppedConnection!!.disconnected)

        online = true
        var resetConnection: FakeHttpURLConnection? = null
        val resetDownloader = HttpFilterListDownloader(status, 60_000) { url ->
            val stream = object : InputStream() {
                override fun read(): Int = throw IOException("reset by peer")
            }
            FakeHttpURLConnection(url, 200, stream).also { resetConnection = it }
        }
        try {
            resetDownloader.fetch("https://lists.invalid/reset.txt", etag = null, lastModified = null, allowExpensive = true)
            fail("expected IOException")
        } catch (error: IOException) {
            assertFalse(error is NetworkUnavailableException)
            assertEquals("reset by peer", error.message)
        }
        assertTrue(resetConnection!!.disconnected)

        online = true
        var oversizedConnection: FakeHttpURLConnection? = null
        val oversizedDownloader = HttpFilterListDownloader(status, 60_000) { url ->
            var emitted = 0
            val stream = object : InputStream() {
                override fun read(): Int = 'a'.code

                override fun read(b: ByteArray, off: Int, len: Int): Int {
                    emitted += len
                    if (emitted >= FilterLists.MAX_LIST_BYTES) online = false
                    return len
                }
            }
            FakeHttpURLConnection(url, 200, stream).also { oversizedConnection = it }
        }
        try {
            oversizedDownloader.fetch("https://lists.invalid/large.txt", etag = null, lastModified = null, allowExpensive = true)
            fail("expected ResponseTooLargeException")
        } catch (_: ResponseTooLargeException) {
        }
        assertTrue(oversizedConnection!!.disconnected)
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

    @Test
    fun filterListsDefersDueUpdateOnOnlineMeteredNetworkWithoutMarkingOffline() = runBlocking {
        val catalog = FilterListCatalog("test", listOf(Fixture.entry("good", updateAfter = 5)))
        TempDirectory().use { directory ->
            val downloadedAt = 1_800_000_000_000L
            val sixDaysLater = downloadedAt + 6L * 86_400_000L
            File(directory.file, "Lists").apply { mkdirs() }.resolve("good.txt").writeText("||ads.example^\n")
            File(directory.file, "filters.json").writeText(
                """{"lists":{"good":{"downloadedAt":$downloadedAt,"ruleCount":1,"skipped":0}}}""",
            )
            val opened = AtomicInteger()
            val downloader = HttpFilterListDownloader(
                object : NetworkStatus {
                    override val isOnline = true
                    override val isExpensive = true
                },
                60_000,
            ) { url ->
                opened.incrementAndGet()
                throw AssertionError("unexpected fetch of $url")
            }
            val lists = FilterLists(
                directory.file,
                InMemoryBlockingStore(),
                downloader,
                languages = listOf("en-US"),
                isMobile = true,
                catalog = catalog,
                clock = { sixDaysLater },
            )

            lists.updateIfNeeded(sixDaysLater)

            assertEquals(0, opened.get())
            assertFalse(lists.state.value.isOffline)
            assertEquals(FilterListState.Ready, lists.list("good")!!.state)
            assertEquals(downloadedAt, lists.state.value.lastUpdated)
        }
    }
}
