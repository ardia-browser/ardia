package com.ardia.blocking

import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class ContentBlockerTest {
    private val catalog = FilterListCatalog(
        "test",
        listOf(
            Fixture.entry("easylist"),
            Fixture.entry("easyprivacy", group = "privacy"),
            Fixture.entry("fanboy-cookiemonster", group = "annoyances", group2 = "cookies"),
        ),
    )

    private fun Fixture.serveSamples() {
        downloader.serve("https://lists.test/easylist.txt", resource("easylist-sample.txt"))
        downloader.serve("https://lists.test/easyprivacy.txt", resource("easyprivacy-sample.txt"))
        downloader.serve("https://lists.test/fanboy-cookiemonster.txt", resource("cookie-sample.txt"))
    }

    @Test
    fun seedsWorkAtOnceAndDownloadedListsJoinAfterTheRefresh() = runBlocking {
        Fixture(catalog).use { fixture ->
            fixture.serveSamples()
            val blocker = ContentBlocker(BlockingSettings(fixture.store), fixture.lists(), fixture.scope)
            assertEquals(ContentBlockerState.Preparing, blocker.state.value)
            assertTrue(blocker.blocks("https://securepubads.g.doubleclick.net/gpt.js", "https://news.test/", false))
            assertFalse(blocker.blocks("https://000491b06a.com/x", "https://news.test/", false))
            blocker.prepare()
            assertEquals(ContentBlockerState.Ready(null), blocker.state.value)
            blocker.refreshIfDue(fixture.clock.now)
            assertEquals(ContentBlockerState.Ready(fixture.clock.now), blocker.state.value)
            assertTrue(blocker.blocks("https://000491b06a.com/x", "https://news.test/", false))
            assertTrue(blocker.blocks("https://www.googletagmanager.com/gtm.js", "https://news.test/", false))
            assertFalse(blocker.blocks("https://www.googletagmanager.com/gtm.js", "https://9to5mac.com/", false))
            assertTrue(blocker.engine.stats.blockRules > 400)
        }
    }

    @Test
    fun aListRuleOverBudgetIsLeftOutReportedPerEngineAndTheRestStillBlock() = runBlocking {
        Fixture(catalog).use { fixture ->
            fixture.serveSamples()
            fixture.downloader.serve("https://lists.test/easylist.txt", resource("easylist-sample.txt") + "\n/x[a-z]{0,1000}y/\n")
            val reported = java.util.concurrent.CopyOnWriteArrayList<Int>()
            val blocker = ContentBlocker(BlockingSettings(fixture.store), fixture.lists(), fixture.scope, onRegexRulesOverBudget = { reported += it })
            blocker.refreshIfDue(fixture.clock.now)
            assertEquals(1, blocker.engine.stats.regexRulesOverBudget)
            assertEquals("each installed engine reports its distinct rules once", listOf(1), reported.distinct())
            assertFalse(blocker.blocks("https://site.test/xabcy", "https://news.test/", false))
            assertTrue(blocker.blocks("https://000491b06a.com/x", "https://news.test/", false))
        }
    }

    @Test
    fun aRelaunchServesTheCachedListsWithoutTheNetwork() = runBlocking {
        Fixture(catalog).use { fixture ->
            fixture.serveSamples()
            ContentBlocker(BlockingSettings(fixture.store), fixture.lists(), fixture.scope).refreshIfDue(fixture.clock.now)
            val calls = fixture.downloader.calls.get()
            fixture.downloader.online = false
            val lists = fixture.lists()
            val relaunched = ContentBlocker(BlockingSettings(fixture.store), lists, fixture.scope)
            relaunched.prepare()
            assertEquals(0, lists.lastBuildStats.parsed)
            assertEquals(3, lists.lastBuildStats.reused)
            assertTrue(relaunched.blocks("https://000491b06a.com/x", "https://news.test/", false))
            relaunched.refreshIfDue(fixture.clock.now)
            assertEquals(calls, fixture.downloader.calls.get())
        }
    }

    @Test
    fun scriptsFollowTheSwitchesAndTheSiteException() = runBlocking {
        Fixture(catalog).use { fixture ->
            fixture.serveSamples()
            val settings = BlockingSettings(fixture.store)
            val blocker = ContentBlocker(settings, fixture.lists(), fixture.scope)
            blocker.refreshIfDue(fixture.clock.now)
            val start = blocker.scriptsAtDocumentStart("https://fruugo.co.nz/basket")
            assertEquals(2, start.size)
            assertTrue(start[1].contains("#CookieBanner"))
            assertEquals(listOf(BlockingScripts.consent), blocker.scriptsAtDocumentEnd("https://fruugo.co.nz/basket"))
            assertTrue(blocker.scriptsAtDocumentStart("about:blank").isEmpty())

            settings.hidesCookieBanners = false
            assertTrue(blocker.scriptsAtDocumentEnd("https://fruugo.co.nz/basket").isEmpty())
            assertFalse(blocker.scriptsAtDocumentStart("https://fruugo.co.nz/basket").joinToString().contains("#CookieBanner"))
            settings.hidesCookieBanners = true

            assertEquals("Blockers disabled for fruugo.co.nz", blocker.setBlockersEnabled("https://fruugo.co.nz/x", false))
            assertFalse(blocker.blockersEnabled("https://fruugo.co.nz/"))
            assertTrue(blocker.scriptsAtDocumentStart("https://fruugo.co.nz/basket").isEmpty())
            assertTrue(blocker.scriptsAtDocumentEnd("https://fruugo.co.nz/basket").isEmpty())
            assertFalse(blocker.blocks("https://securepubads.g.doubleclick.net/gpt.js", "https://fruugo.co.nz/", false))
            assertEquals("Blockers enabled for fruugo.co.nz", blocker.setBlockersEnabled("https://fruugo.co.nz/x", true))
            assertTrue(blocker.blocks("https://securepubads.g.doubleclick.net/gpt.js", "https://fruugo.co.nz/", false))
            assertNull(blocker.setBlockersEnabled("about:blank", false))
        }
    }

    @Test
    fun aPageFilterBlocksAFrameItsAcceptHeaderGivesAway() = runBlocking {
        Fixture(catalog).use { fixture ->
            fixture.serveSamples()
            val blocker = ContentBlocker(BlockingSettings(fixture.store), fixture.lists(), fixture.scope)
            blocker.refreshIfDue(fixture.clock.now)
            val counter = BlockedResourceCounter()
            val page = blocker.pageFilter(counter = counter)
            val frame = "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,image/apng,*/*;q=0.8,application/signed-exchange;v=b3;q=0.7"
            val offer = "https://offers.example/go?id=1&subaffid=%7Bclick%7D"
            assertFalse(page.blocks(offer, "https://news.test/", false))
            assertFalse(page.blocks(offer, "https://news.test/", false, "*/*"))
            assertTrue(page.blocks(offer, "https://news.test/", false, frame))
            assertFalse(page.blocks(offer, offer, true, frame))
            assertEquals(1, counter.count.value)
        }
    }

    @Test
    fun aPageFilterCountsWhatItBlocksAndKeepsPrivateExemptionsApart() = runBlocking {
        Fixture(catalog).use { fixture ->
            val settings = BlockingSettings(fixture.store)
            val blocker = ContentBlocker(settings, fixture.lists(), fixture.scope)
            val counter = BlockedResourceCounter()
            val page = blocker.pageFilter(isPrivate = true, counter = counter)
            assertTrue(page.blocks("https://securepubads.g.doubleclick.net/gpt.js", "https://news.test/", false))
            assertTrue(page.blocks("https://ib.adnxs.com/ut/v3", "https://news.test/", false))
            assertFalse(page.blocks("https://news.test/app.js", "https://news.test/", false))
            assertEquals(2, counter.count.value)
            blocker.setBlockersEnabled("https://news.test/", false, isPrivate = true)
            assertFalse(page.blocks("https://ib.adnxs.com/ut/v3", "https://news.test/", false))
            assertTrue(blocker.blocks("https://ib.adnxs.com/ut/v3", "https://news.test/", false))
            assertEquals(2, counter.count.value)
            counter.reset()
            assertEquals(0, counter.count.value)
        }
    }

    @Test
    fun aFailedBuildFromCachedListsKeepsSeedsDiscardsCacheReportsFailureAndRecoversOnRetry() = runBlocking {
        Fixture(catalog).use { fixture ->
            fixture.serveSamples()
            ContentBlocker(BlockingSettings(fixture.store), fixture.lists(), fixture.scope).refreshIfDue(fixture.clock.now)
            val lists = fixture.lists()
            assertTrue(lists.sourceFile("easylist").isFile)
            assertTrue(lists.compiledFile("easylist").isFile)
            val failNext = AtomicBoolean(true)
            val failures = AtomicInteger(0)
            val installed = AtomicInteger(0)
            val blocker = ContentBlocker(
                BlockingSettings(fixture.store),
                lists,
                fixture.scope,
                onEngineInstalled = { installed.incrementAndGet() },
                onEngineBuildFailed = { failures.incrementAndGet() },
                engineBuilder = { sources ->
                    if (sources.any { it.list.id == "easylist" } && failNext.getAndSet(false)) {
                        throw IllegalStateException("corrupt cached engine build")
                    }
                    FilterEngine.build(sources)
                },
            )
            blocker.prepare()
            assertEquals(1, failures.get())
            assertEquals(0, installed.get())
            assertTrue(blocker.state.value is ContentBlockerState.Failed)
            assertTrue(blocker.blocks("https://securepubads.g.doubleclick.net/gpt.js", "https://news.test/", false))
            assertFalse(lists.sourceFile("easylist").exists())
            assertFalse(lists.compiledFile("easylist").exists())

            val downloadsBefore = fixture.downloader.calls.get()
            blocker.refreshIfDue(fixture.clock.now)
            assertTrue(fixture.downloader.calls.get() > downloadsBefore)
            assertTrue(blocker.state.value is ContentBlockerState.Ready)
            assertEquals(1, installed.get())
            assertTrue(blocker.blocks("https://000491b06a.com/x", "https://news.test/", false))
        }
    }

    @Test
    fun aPersistentlyFailingListStopsRetryingAtTheBoundSoColdStartsDoNotLoop() = runBlocking {
        Fixture(catalog).use { fixture ->
            fixture.serveSamples()
            ContentBlocker(BlockingSettings(fixture.store), fixture.lists(), fixture.scope).refreshIfDue(fixture.clock.now)

            val firstAttempts = AtomicInteger(0)
            val firstFailures = AtomicInteger(0)
            val firstBlocker = ContentBlocker(
                BlockingSettings(fixture.store),
                fixture.lists(),
                fixture.scope,
                onEngineBuildFailed = { firstFailures.incrementAndGet() },
                engineBuilder = { sources ->
                    if (sources.any { it.list.id == "easylist" }) {
                        firstAttempts.incrementAndGet()
                        throw StackOverflowError("bad list")
                    }
                    FilterEngine.build(sources)
                },
            )
            firstBlocker.prepare()
            firstBlocker.refreshIfDue(fixture.clock.now)
            assertEquals(FilterLists.MAX_BUILD_RETRIES, firstAttempts.get())
            assertEquals(FilterLists.MAX_BUILD_RETRIES, firstFailures.get())
            assertTrue(firstBlocker.state.value is ContentBlockerState.Failed)
            assertTrue(firstBlocker.blocks("https://securepubads.g.doubleclick.net/gpt.js", "https://news.test/", false))

            val downloadsAfterExhaustion = fixture.downloader.calls.get()
            val secondAttempts = AtomicInteger(0)
            val secondFailures = AtomicInteger(0)
            val secondBlocker = ContentBlocker(
                BlockingSettings(fixture.store),
                fixture.lists(),
                fixture.scope,
                onEngineBuildFailed = { secondFailures.incrementAndGet() },
                engineBuilder = { sources ->
                    if (sources.any { it.list.id == "easylist" }) {
                        secondAttempts.incrementAndGet()
                        throw StackOverflowError("bad list")
                    }
                    FilterEngine.build(sources)
                },
            )
            secondBlocker.prepare()
            secondBlocker.refreshIfDue(fixture.clock.now)
            assertEquals(0, secondAttempts.get())
            assertEquals(0, secondFailures.get())
            assertEquals(downloadsAfterExhaustion, fixture.downloader.calls.get())
            assertTrue(secondBlocker.state.value is ContentBlockerState.Failed)
            assertTrue(secondBlocker.blocks("https://securepubads.g.doubleclick.net/gpt.js", "https://news.test/", false))

            val recovered = AtomicInteger(0)
            val manualBlocker = ContentBlocker(
                BlockingSettings(fixture.store),
                fixture.lists(),
                fixture.scope,
                onEngineInstalled = { recovered.incrementAndGet() },
            )
            manualBlocker.refreshIfDue(fixture.clock.now, force = true)
            assertTrue(manualBlocker.state.value is ContentBlockerState.Ready)
            assertTrue(recovered.get() >= 1)
            assertTrue(manualBlocker.blocks("https://000491b06a.com/x", "https://news.test/", false))
        }
    }

    @Test
    fun aFailedUpdateKeepsThePreviousEngineBlockingUntilALaterBuildSucceeds() = runBlocking {
        Fixture(catalog).use { fixture ->
            fixture.serveSamples()
            val shouldFail = AtomicBoolean(false)
            val failures = AtomicInteger(0)
            val blocker = ContentBlocker(
                BlockingSettings(fixture.store),
                fixture.lists(),
                fixture.scope,
                onEngineBuildFailed = { failures.incrementAndGet() },
                engineBuilder = { sources ->
                    if (shouldFail.get() && sources.any { it.list.id == "easylist" }) {
                        throw RuntimeException("broken update")
                    }
                    FilterEngine.build(sources)
                },
            )
            blocker.refreshIfDue(fixture.clock.now)
            assertTrue(blocker.blocks("https://000491b06a.com/x", "https://news.test/", false))

            shouldFail.set(true)
            fixture.downloader.serve("https://lists.test/easylist.txt", resource("easylist-sample.txt") + "\n||fresh-ad.example^\n")
            blocker.refreshIfDue(fixture.clock.now, force = true)
            assertEquals(1, failures.get())
            assertTrue(blocker.state.value is ContentBlockerState.Failed)
            assertTrue(blocker.blocks("https://000491b06a.com/x", "https://news.test/", false))
            assertFalse(blocker.blocks("https://fresh-ad.example/ad.js", "https://news.test/", false))

            shouldFail.set(false)
            blocker.refreshIfDue(fixture.clock.now, force = true)
            assertTrue(blocker.state.value is ContentBlockerState.Ready)
            assertTrue(blocker.blocks("https://fresh-ad.example/ad.js", "https://news.test/", false))
        }
    }

    @Test
    fun cancellationDuringBuildPropagatesWithoutCountingFailureOrDiscardingCache() = runBlocking {
        Fixture(catalog).use { fixture ->
            fixture.serveSamples()
            ContentBlocker(BlockingSettings(fixture.store), fixture.lists(), fixture.scope).refreshIfDue(fixture.clock.now)
            val lists = fixture.lists()
            val failures = AtomicInteger(0)
            val cancelOnce = AtomicBoolean(true)
            val blocker = ContentBlocker(
                BlockingSettings(fixture.store),
                lists,
                fixture.scope,
                onEngineBuildFailed = { failures.incrementAndGet() },
                engineBuilder = { sources ->
                    if (sources.any { it.list.id == "easylist" } && cancelOnce.getAndSet(false)) {
                        throw CancellationException("caller cancelled")
                    }
                    FilterEngine.build(sources)
                },
            )
            var caught: Throwable? = null
            try {
                blocker.prepare()
            } catch (error: Throwable) {
                caught = error
            }
            assertTrue(caught is CancellationException)
            assertEquals(0, failures.get())
            assertTrue(lists.sourceFile("easylist").isFile)
            assertTrue(lists.compiledFile("easylist").isFile)

            blocker.prepare()
            assertTrue(blocker.state.value is ContentBlockerState.Ready)
            assertTrue(blocker.blocks("https://000491b06a.com/x", "https://news.test/", false))
        }
    }
}
