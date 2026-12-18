package com.ardia.phone

import com.ardia.blocking.ContentBlockerState
import com.ardia.blocking.FetchResponse
import com.ardia.blocking.FilterEngine
import com.ardia.blocking.FilterListCatalog
import com.ardia.blocking.FilterListDownloader
import com.ardia.blocking.FilterLists
import com.ardia.blocking.NetworkUnavailableException
import java.io.File
import java.nio.file.Files
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PhoneBlockingStartTest {
    private val app = RuntimeEnvironment.getApplication()
    private lateinit var directory: File

    private val catalog = FilterListCatalog(
        "test",
        listOf(
            FilterListCatalog.Entry(
                id = "easylist",
                title = "EasyList",
                group = "ads",
                urls = listOf("https://lists.test/easylist.txt"),
                off = false,
                updateAfter = 5,
            ),
        ),
    )

    private class TestDownloader(var online: Boolean = true) : FilterListDownloader {
        val calls = AtomicInteger(0)

        override suspend fun fetch(url: String, etag: String?, lastModified: String?, allowExpensive: Boolean): FetchResponse {
            calls.incrementAndGet()
            if (!online) throw NetworkUnavailableException()
            return FetchResponse(200, "! Title: EasyList\n||cached-ad.example^\n".toByteArray(Charsets.UTF_8), etag = "\"v1\"", lastModified = null)
        }
    }

    @Before
    fun setUp() {
        directory = Files.createTempDirectory("phone-blocking-start").toFile()
        app.getSharedPreferences(PhoneBlocking.PREFERENCES, android.content.Context.MODE_PRIVATE).edit().clear().commit()
        PendingCounts.clear(app)
        UsageConsent.set(app, false)
    }

    @After
    fun tearDown() {
        directory.deleteRecursively()
        PendingCounts.clear(app)
        UsageConsent.set(app, false)
    }

    @Test
    fun appStartSurvivesFailingCachedBuildCountsFailureWithConsentAndDoesNotRepeatOnNextStart() = runBlocking {
        val now = 1_700_000_000_000L
        val downloader = TestDownloader(online = true)
        val seedScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val initial = PhoneBlocking(
                context = app,
                downloader = downloader,
                catalog = catalog,
                directory = directory,
                scope = seedScope,
                clock = { now },
                engineBuilder = FilterEngine::build,
                writeCount = { it() },
            )
            initial.startJob().join()
            assertTrue(initial.pageFilter(isPrivate = false).blocks("https://cached-ad.example/x", "https://news.test/", false))
        } finally {
            seedScope.cancel()
        }

        UsageConsent.set(app, true)
        PendingCounts.clear(app)

        val firstAttempts = AtomicInteger(0)
        val firstScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val coldStartOne = PhoneBlocking(
                context = app,
                downloader = downloader,
                catalog = catalog,
                directory = directory,
                scope = firstScope,
                clock = { now },
                engineBuilder = { sources ->
                    if (sources.any { it.list.id == "easylist" }) {
                        firstAttempts.incrementAndGet()
                        throw StackOverflowError("bad cached list")
                    }
                    FilterEngine.build(sources)
                },
                writeCount = { it() },
            )
            coldStartOne.startJob().join()
            assertEquals(FilterLists.MAX_BUILD_RETRIES, firstAttempts.get())
            assertTrue(coldStartOne.blocker.state.value is ContentBlockerState.Failed)
            assertTrue(coldStartOne.pageFilter(isPrivate = false).blocks("https://securepubads.g.doubleclick.net/gpt.js", "https://news.test/", false))
            assertEquals(mapOf(PendingCounts.BLOCKER_ENGINE_BUILDS_FAILED to FilterLists.MAX_BUILD_RETRIES), PendingCounts.take(app))
        } finally {
            firstScope.cancel()
        }

        val downloadsBeforeSecondStart = downloader.calls.get()
        val secondAttempts = AtomicInteger(0)
        val secondScope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val coldStartTwo = PhoneBlocking(
                context = app,
                downloader = downloader,
                catalog = catalog,
                directory = directory,
                scope = secondScope,
                clock = { now },
                engineBuilder = { sources ->
                    if (sources.any { it.list.id == "easylist" }) {
                        secondAttempts.incrementAndGet()
                        throw StackOverflowError("bad cached list")
                    }
                    FilterEngine.build(sources)
                },
                writeCount = { it() },
            )
            coldStartTwo.startJob().join()
            assertEquals(0, secondAttempts.get())
            assertEquals(downloadsBeforeSecondStart, downloader.calls.get())
            assertEquals(emptyMap<String, Int>(), PendingCounts.take(app))
            assertTrue(coldStartTwo.pageFilter(isPrivate = false).blocks("https://securepubads.g.doubleclick.net/gpt.js", "https://news.test/", false))
        } finally {
            secondScope.cancel()
        }
    }

    @Test
    fun failedBuildIsNotCountedWhenUsageConsentIsOff() = runBlocking {
        val now = 1_700_000_000_000L
        val downloader = TestDownloader(online = true)
        UsageConsent.set(app, false)
        PendingCounts.clear(app)
        val scope = CoroutineScope(SupervisorJob() + Dispatchers.Default)
        try {
            val blocking = PhoneBlocking(
                context = app,
                downloader = downloader,
                catalog = catalog,
                directory = directory,
                scope = scope,
                clock = { now },
                engineBuilder = { sources ->
                    if (sources.any { it.list.id == "easylist" }) throw IllegalStateException("fail")
                    FilterEngine.build(sources)
                },
                writeCount = { it() },
            )
            blocking.startJob().join()
            assertTrue(blocking.blocker.state.value is ContentBlockerState.Failed)
            assertEquals(emptyMap<String, Int>(), PendingCounts.take(app))
        } finally {
            scope.cancel()
        }
    }
}
