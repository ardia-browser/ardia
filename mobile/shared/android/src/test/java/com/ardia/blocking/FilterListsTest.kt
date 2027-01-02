package com.ardia.blocking

import java.io.File
import java.util.concurrent.CountDownLatch
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CompletableDeferred
import kotlinx.coroutines.Job
import kotlinx.coroutines.cancelAndJoin
import kotlinx.coroutines.launch
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class FilterListsTest {
    @Test
    fun defaultsMatchUBlockOriginPlusTheDevicesLanguageAndCookieNotices() {
        val catalog = FilterListCatalog.bundled
        assertEquals("1.75.0", catalog.ubo)
        val ubo = setOf("ublock-filters", "ublock-badware", "ublock-privacy", "ublock-unbreak", "ublock-quick-fixes", "easylist", "easyprivacy", "urlhaus-1", "plowe-0")
        assertEquals(ubo, catalog.lists.filter { !it.off }.map { it.id }.toSet())
        assertEquals(ubo + "fanboy-cookiemonster", catalog.defaultSelection(listOf("en-US"), isMobile = false))
        assertEquals(ubo - FilterListCatalog.OVER_PHONE_BUDGET + setOf("fanboy-cookiemonster", "DEU-0", "adguard-mobile"), catalog.defaultSelection(listOf("de-DE", "en-GB"), isMobile = true))
        assertTrue("spa-1" in catalog.defaultSelection(listOf("pt-BR"), isMobile = false))
        assertTrue(catalog.lists.all { entry -> entry.urls.isNotEmpty() && entry.urls.all { it.startsWith("https://") } })
        assertEquals(BlockingCategory.COOKIE_BANNERS, catalog.lists.first { it.id == "fanboy-cookiemonster" }.category)
        assertEquals(BlockingCategory.TRACKERS, catalog.lists.first { it.id == "easyprivacy" }.category)
        assertEquals(BlockingCategory.ADS, catalog.lists.first { it.id == "easylist" }.category)
    }

    @Test
    fun aPhoneThatSavedTheOldDefaultsDropsTheListOverItsBudgetOnceAndKeepsALaterChoice() {
        Fixture().use { fixture ->
            fixture.store.setStrings(FilterLists.KEY_SELECTION, listOf("easylist", "urlhaus-1"))
            val first = fixture.lists()
            assertEquals(listOf("easylist"), fixture.store.strings(FilterLists.KEY_SELECTION))
            runBlocking { first.setEnabled("urlhaus-1", true).join() }
            fixture.lists()
            assertEquals(listOf("easylist", "urlhaus-1"), fixture.store.strings(FilterLists.KEY_SELECTION))
        }
    }

    @Test
    fun aFailedDownloadKeepsTheLastGoodBuild() = runBlocking {
        Fixture(FilterListCatalog("test", listOf(Fixture.entry("good"), Fixture.entry("spare", off = true)))).use { fixture ->
            val lists = fixture.lists()
            fixture.downloader.serve("https://lists.test/good.txt", "! Title: Good\n||ads.example^\n||tracker.example^\$third-party\n##.ad\n##+js(nope)")
            lists.updateNow()
            val first = lists.list("good")!!
            assertEquals(3, first.ruleCount)
            assertEquals(1, first.skippedCount)
            assertEquals(FilterListState.Ready, first.state)
            assertEquals(fixture.clock.now, first.updatedAt)
            assertEquals(listOf("good"), lists.compiled.value!!.sources.map { it.list.id })
            assertFalse(lists.list("spare")!!.isEnabled)

            fixture.downloader.serve("https://lists.test/good.txt", "", status = 503)
            lists.updateNow()
            assertEquals(listOf("good"), lists.compiled.value!!.sources.map { it.list.id })
            assertEquals(3, lists.list("good")!!.ruleCount)
            assertEquals(FilterListState.Failed(DownloadMessages.SERVER), lists.list("good")!!.state)

            fixture.downloader.serve("https://lists.test/good.txt", "<!doctype html><html><body>Not found</body></html>")
            lists.updateNow()
            assertEquals(1, lists.compiled.value!!.sources.size)
            assertEquals(3, lists.list("good")!!.ruleCount)
            assertEquals(FilterListState.Failed(FilterListError.NotAFilterList.message), lists.list("good")!!.state)

            fixture.downloader.online = false
            lists.updateNow()
            assertTrue(lists.state.value.isOffline)
            assertEquals(FilterListState.Offline, lists.list("good")!!.state)
            assertEquals(3, lists.list("good")!!.ruleCount)
        }
    }

    @Test
    fun customListsAreValidatedAndMyFiltersApplyLast() = runBlocking {
        Fixture().use { fixture ->
            val lists = fixture.lists()
            fixture.downloader.serve("https://lists.test/page.html", "<!doctype html><html><body>Hello</body></html>")
            fixture.downloader.serve("https://lists.test/mine.txt", "! Title: Neighbourhood List\n||local-ads.example^\n@@||friend.example^")
            assertEquals(FilterListError.InvalidAddress.message, lists.addList("http://lists.test/x.txt"))
            assertEquals(FilterListError.NotAFilterList.message, lists.addList("https://lists.test/page.html"))
            assertEquals(DownloadMessages.NOT_FOUND, lists.addList("https://lists.test/missing.txt"))
            assertNull(lists.addList("https://lists.test/mine.txt"))
            assertEquals(FilterListError.AlreadyAdded.message, lists.addList("https://lists.test/mine.txt"))
            val added = lists.state.value.lists.first { it.isCustom }
            assertEquals("Neighbourhood List", added.title)
            assertTrue(added.isEnabled && added.group == FilterListGroup.CUSTOM)
            assertEquals(2, added.ruleCount)

            val result = lists.applyMyFilters("||friend.example^\nnews.example##.paywall\n##+js(skip)")
            assertEquals(MyFiltersResult(2, 1), result)
            val sources = lists.compiled.value!!.sources
            assertTrue(sources.any { it.isOwner && it.list.id == FilterLists.MY_FILTERS_ID && it.category == null })

            val engine = FilterEngine.build(sources)
            assertTrue(engine.blocks("https://friend.example/x", "https://a.test/"))
            assertTrue(engine.blocks("https://local-ads.example/x", "https://a.test/"))

            val reloaded = fixture.lists()
            assertTrue(reloaded.state.value.myFilters.contains("news.example##.paywall"))
            assertTrue(reloaded.state.value.lists.any { it.isCustom && it.title == "Neighbourhood List" })
            reloaded.loadCompiled()
            assertEquals(sources.size, reloaded.compiled.value!!.sources.size)
            assertEquals(MyFiltersResult(2, 1), reloaded.state.value.myFiltersResult)

            lists.removeList(added.id).join()
            assertFalse(lists.state.value.lists.any { it.isCustom })
            assertFalse(lists.sourceFile(added.id).exists())
            assertTrue(lists.compiled.value!!.sources.none { it.list.id == added.id })
        }
    }

    @Test
    fun aListRemovedWhileItsUpdateDownloadsLeavesNothingBehind() = runBlocking {
        for (etag in listOf(null, "same")) Fixture().use { fixture ->
            val url = "https://lists.test/own.txt"
            fixture.downloader.serve(url, "||old.example^", etag = etag)
            val lists = fixture.lists()
            val id = lists.addCustomList(url).id
            fixture.downloader.beforeReply = { lists.removeList(id).join() }
            if (etag == null) lists.updateNow() else lists.updateIfNeeded(fixture.clock.now + 30L * 86_400_000L)
            assertNull("the update ran", fixture.downloader.beforeReply)
            assertNull(lists.list(id))
            val left = fixture.directory.file.walk().filter { it.isFile && (id in it.name || id in it.readText()) }.toList()
            assertEquals(emptyList<File>(), left)
        }
    }

    @Test
    fun aListRemovedBeforeItsTurnLeavesNoFailureForWhenItIsAddedAgain() = runBlocking {
        Fixture().use { fixture ->
            val urls = listOf("https://lists.test/a.txt", "https://lists.test/b.txt")
            for (url in urls) fixture.downloader.serve(url, "||ads.example^")
            val lists = fixture.lists()
            val ids = urls.map { lists.addCustomList(it).id }
            fixture.downloader.requests.clear()
            fixture.downloader.beforeReply = { lists.removeList(ids[1]).join() }
            lists.updateNow()
            assertEquals(urls.take(1), fixture.downloader.requests.map { it.url })
            assertEquals(ids.take(1), lists.state.value.lists.filter { it.isCustom }.map { it.id })
            assertEquals(FilterListState.Ready, lists.addCustomList(urls[1]).state)
        }
    }

    @Test
    fun aListAddedAgainWhileItsOldUpdateDownloadsKeepsTheNewerText() = runBlocking {
        Fixture().use { fixture ->
            val url = "https://lists.test/own.txt"
            fixture.downloader.serve(url, "||old.example^")
            val lists = fixture.lists()
            val id = lists.addCustomList(url).id
            fixture.downloader.beforeReply = {
                lists.removeList(id).join()
                fixture.downloader.serve(url, "||new.example^")
                lists.addCustomList(url)
            }
            lists.updateNow()
            assertEquals("||new.example^", lists.sourceFile(id).readText())
            assertNotNull(lists.list(id))
        }
    }

    @Test
    fun anOlderDownloadThatEndsLastNeverReplacesTheNewerText() = runBlocking {
        Fixture().use { fixture ->
            val url = "https://lists.test/own.txt"
            fixture.downloader.serve(url, "||first.example^")
            val lists = fixture.lists()
            val id = lists.addCustomList(url).id
            fixture.downloader.serve(url, "||older.example^", etag = "older")
            fixture.downloader.beforeReply = {
                fixture.downloader.serve(url, "||newer.example^", etag = "newer")
                lists.updateNow()
                assertEquals("||newer.example^", lists.sourceFile(id).readText())
            }
            lists.updateNow()
            assertEquals("||newer.example^", lists.sourceFile(id).readText())
            assertEquals(FilterListState.Ready, lists.list(id)!!.state)
            lists.updateIfNeeded(fixture.clock.now + 30L * 86_400_000L)
            assertEquals("newer", fixture.downloader.requests.last().etag)
        }
    }

    @Test
    fun anOlderDownloadThatEndsLeavesTheNewerOneShownAsDownloading() = runBlocking {
        Fixture().use { fixture ->
            val url = "https://lists.test/own.txt"
            fixture.downloader.serve(url, "||ads.example^")
            val lists = fixture.lists()
            val id = lists.addCustomList(url).id
            val newerWaits = CompletableDeferred<Unit>()
            val newerMayEnd = CompletableDeferred<Unit>()
            var newer: Job? = null
            fixture.downloader.beforeReply = {
                lists.removeList(id).join()
                lists.addCustomList(url)
                fixture.downloader.beforeReply = {
                    newerWaits.complete(Unit)
                    newerMayEnd.await()
                }
                newer = launch { lists.updateNow() }
                newerWaits.await()
            }
            lists.updateNow()
            assertEquals(FilterListState.Downloading, lists.list(id)!!.state)
            assertTrue(lists.state.value.isUpdating)
            newerMayEnd.complete(Unit)
            newer!!.join()
            assertEquals(FilterListState.Ready, lists.list(id)!!.state)
            assertFalse(lists.state.value.isUpdating)
        }
    }

    @Test
    fun easyPrivacyLetsXFetchItsAppContextBeforeAndAfterRelaunch() = runBlocking {
        val page = "https://x.com/home"
        val paths = listOf("x.com/i/api/1.1/graphql/app_context.json", "x.com/1.1/graphql/app_context.json")
        val text = paths.joinToString("\n") { "||$it" } + "\n||x.com/i/api/1.1/graphql/error_log.json"
        Fixture(FilterListCatalog("test", listOf(Fixture.entry("easyprivacy", group = "privacy")))).use { fixture ->
            fixture.downloader.serve("https://lists.test/easyprivacy.txt", text)
            val lists = fixture.lists()
            lists.updateNow()
            val relaunched = fixture.lists()
            relaunched.loadCompiled()
            assertEquals(1, relaunched.lastBuildStats.reused)
            val other = engineOf(text)
            for (state in listOf(lists, relaunched)) {
                val engine = FilterEngine.build(state.compiled.value!!.sources)
                for (path in paths) {
                    val url = "https://$path"
                    assertTrue(other.blocks(url, page, type = RequestType.XHR))
                    assertFalse(engine.blocks(url, page, type = RequestType.XHR))
                    assertFalse(engine.blocks("$url?variables=1", page, accept = "application/json"))
                    assertTrue(engine.blocks("$url/extra", page, type = RequestType.XHR))
                    assertTrue(engine.blocks(url, page, type = RequestType.OTHER))
                    assertTrue(engine.blocks(url, page, type = RequestType.SCRIPT))
                    assertTrue(engine.blocks(url, "https://example.org/", type = RequestType.XHR))
                    assertTrue(engine.blocks(url, null, type = RequestType.XHR))
                }
                assertTrue(engine.blocks("https://x.com/i/api/1.1/graphql/error_log.json", page, type = RequestType.XHR))
            }
        }
    }

    @Test
    fun easyPrivacyLetsHotstarSaveWatchHistory() {
        val rules = "||bifrost-api.hotstar.com^\n||logs.hotstar.com^\n||hotstar.com/v1/track"
        val page = "https://www.hotstar.com/in/shows/1"
        val heartbeat = "https://bifrost-api.hotstar.com/v2/heartbeat"
        val engine = FilterEngine.build(listOf(EngineSource(FilterParser.parse(rules, "easyprivacy"), BlockingCategory.TRACKERS)))
        assertTrue(engineOf(rules).blocks(heartbeat, page, type = RequestType.XHR))
        assertFalse(engine.blocks(heartbeat, page, type = RequestType.XHR))
        assertTrue(engine.blocks(heartbeat, "https://example.org/", type = RequestType.XHR))
        val narrower = FilterParser.parse("||bifrost-api.hotstar.com/v2/heartbeat^", "easyprivacy")
        assertFalse(FilterEngine.build(listOf(EngineSource(narrower, BlockingCategory.TRACKERS))).blocks(heartbeat, page, type = RequestType.XHR))
        assertTrue(engine.blocks(heartbeat, null, type = RequestType.XHR))
        assertTrue(engine.blocks("https://logs.hotstar.com/event", page, type = RequestType.XHR))
        assertTrue(engine.blocks("https://www.hotstar.com/v1/track", page, type = RequestType.XHR))
    }

    @Test
    fun launchReadsTheCompiledCacheInsteadOfParsing() = runBlocking {
        Fixture(FilterListCatalog("test", listOf(Fixture.entry("easylist"), Fixture.entry("easyprivacy", group = "privacy")))).use { fixture ->
            fixture.downloader.serve("https://lists.test/easylist.txt", resource("easylist-sample.txt"))
            fixture.downloader.serve("https://lists.test/easyprivacy.txt", resource("easyprivacy-sample.txt"))
            fixture.lists().updateNow()

            val relaunched = fixture.lists()
            assertNull(relaunched.compiled.value)
            val source = relaunched.sourceFile("easylist")
            val modified = source.lastModified()
            val swapped = source.readText().replace("||000491b06a.com^", "||000491b06a.org^")
            source.writeText(swapped)
            source.setLastModified(modified)
            relaunched.loadCompiled()
            assertEquals(FilterLists.BuildStats(reused = 2, parsed = 0, millis = relaunched.lastBuildStats.millis), relaunched.lastBuildStats)
            val engine = FilterEngine.build(relaunched.compiled.value!!.sources)
            assertTrue(engine.blocks("https://000491b06a.com/x", "https://a.test/"))
            assertEquals(BlockingCategory.TRACKERS, relaunched.compiled.value!!.sources.first { it.list.id == "easyprivacy" }.category)

            source.setLastModified(modified + 2000)
            relaunched.rebuild()
            assertEquals(1, relaunched.lastBuildStats.parsed)
            assertEquals(1, relaunched.lastBuildStats.reused)
            val rebuilt = FilterEngine.build(relaunched.compiled.value!!.sources)
            assertTrue(rebuilt.blocks("https://000491b06a.org/x", "https://a.test/"))
        }
    }

    @Test
    fun launchCountsTheRulesOfListsWhoseFirstBuildNeverFinished() = runBlocking {
        Fixture(FilterListCatalog("test", listOf(Fixture.entry("good"), Fixture.entry("spare", off = true)))).use { fixture ->
            fixture.downloader.serve("https://lists.test/good.txt", "||ads.example^\n##.ad\n##+js(nope)", etag = "\"v1\"")
            val first = fixture.lists()
            first.updateNow()
            val finished = fixture.record()
            assertEquals(2, finished.lists.getValue("good").ruleCount)
            for (cached in listOf(true, false)) {
                val interrupted = finished.copy(
                    lists = finished.lists.mapValues { it.value.copy(ruleCount = 0, skipped = 0) },
                    builtAt = null,
                    signature = null,
                )
                first.recordFile.writeText(blockingJson.encodeToString(FilterBuildRecord.serializer(), interrupted))
                if (!cached) assertTrue(first.compiledFile("good").delete())

                val relaunched = fixture.lists()
                assertEquals(0, relaunched.list("good")!!.ruleCount)
                relaunched.loadCompiled()
                assertEquals(if (cached) 1 else 0, relaunched.lastBuildStats.reused)
                assertEquals(2, relaunched.list("good")!!.ruleCount)
                assertEquals(1, relaunched.list("good")!!.skippedCount)
                assertEquals(2, relaunched.state.value.enabledRuleCount)
                assertEquals(interrupted.copy(lists = finished.lists), fixture.record())
            }
        }
    }

    @Test
    fun launchLeavesARecordThatIsAlreadyRightUntouched() = runBlocking {
        Fixture(FilterListCatalog("test", listOf(Fixture.entry("good")))).use { fixture ->
            fixture.downloader.serve("https://lists.test/good.txt", "||ads.example^")
            fixture.lists().updateNow()
            val relaunched = fixture.lists()
            assertTrue(relaunched.recordFile.delete())
            relaunched.loadCompiled()
            assertEquals(1, relaunched.list("good")!!.ruleCount)
            assertFalse(relaunched.recordFile.exists())
        }
    }

    @Test
    fun aListRemovedWhileItCompilesIsNotCountedAgain() = runBlocking {
        for (launching in listOf(true, false)) Fixture(FilterListCatalog("test", listOf(Fixture.entry("other")))).use { fixture ->
            val url = "https://lists.test/own.txt"
            fixture.downloader.serve(url, "||old.example^")
            val id = fixture.lists().addCustomList(url).id
            val queueHeld = CountDownLatch(1)
            val compiled = CountDownLatch(1)
            val store = object : BlockingStore by fixture.store {
                override fun setStrings(key: String, value: List<String>) {
                    queueHeld.countDown()
                    compiled.await(30, TimeUnit.SECONDS)
                    fixture.store.setStrings(key, value)
                }
            }
            val worker = InterruptedWorker()
            val lists = fixture.lists(store, worker)
            val changes = mutableListOf<Job>()
            var held = false
            worker.aroundNext { compile ->
                try {
                    changes += lists.setEnabled("other", false)
                    held = queueHeld.await(30, TimeUnit.SECONDS)
                    changes += lists.removeList(id)
                } finally {
                    compile.run()
                    compiled.countDown()
                }
            }
            fixture.downloader.serve(url, "||new.example^")
            if (launching) lists.loadCompiled() else lists.updateNow()
            changes.forEach { it.join() }
            assertTrue("the removal waited for the compile", held)
            assertNull(lists.list(id))
            assertFalse(id in fixture.record().lists)
        }
    }

    @Test
    fun updatesFollowTheIphonesSchedule() = runBlocking {
        val entries = listOf(Fixture.entry("weekly", updateAfter = 5), Fixture.entry("later", off = true))
        Fixture(FilterListCatalog("test", entries)).use { fixture ->
            val lists = fixture.lists()
            val downloads = fixture.downloader
            downloads.serve("https://lists.test/weekly.txt", "||one.example^", etag = "\"v1\"")
            lists.updateIfNeeded(fixture.clock.now)
            assertEquals(1, downloads.calls.get())
            assertTrue(downloads.requests.last().allowExpensive)

            fixture.clock.advanceDays(4.0)
            lists.updateIfNeeded(fixture.clock.now)
            assertEquals(1, downloads.calls.get())

            fixture.clock.advanceDays(2.0)
            downloads.expensive = true
            lists.updateIfNeeded(fixture.clock.now)
            assertEquals(2, downloads.calls.get())
            assertFalse(downloads.requests.last().allowExpensive)
            assertFalse(lists.state.value.isOffline)
            assertEquals(FilterListState.Ready, lists.list("weekly")!!.state)

            downloads.expensive = false
            lists.updateIfNeeded(fixture.clock.now)
            assertEquals("\"v1\"", downloads.requests.last().etag)
            assertEquals(fixture.clock.now, lists.list("weekly")!!.updatedAt)
            assertEquals(FilterListState.Ready, lists.list("weekly")!!.state)

            fixture.clock.advanceDays(11.0)
            downloads.expensive = true
            downloads.serve("https://lists.test/weekly.txt", "||one.example^\n||two.example^", etag = "\"v2\"")
            lists.updateIfNeeded(fixture.clock.now)
            assertTrue(downloads.requests.last().allowExpensive)
            assertEquals(2, lists.list("weekly")!!.ruleCount)
            assertEquals(fixture.clock.now, lists.state.value.lastUpdated)

            downloads.serve("https://lists.test/later.txt", "||later.example^")
            lists.setEnabled("later", true).join()
            assertEquals(1, lists.list("later")!!.ruleCount)
            assertTrue(lists.compiled.value!!.sources.any { it.list.id == "later" })
            lists.setEnabled("later", false).join()
            assertTrue(lists.compiled.value!!.sources.none { it.list.id == "later" })
        }
    }

    @Test
    fun restoringDefaultsDropsAddedListsAndBringsBackTheDefaultSelection() = runBlocking {
        Fixture(FilterListCatalog("test", listOf(Fixture.entry("base"), Fixture.entry("extra", off = true)))).use { fixture ->
            val lists = fixture.lists()
            fixture.downloader.serve("https://lists.test/base.txt", "||base.example^")
            fixture.downloader.serve("https://lists.test/extra.txt", "||extra.example^")
            fixture.downloader.serve("https://lists.test/own.txt", "||own.example^")
            lists.setEnabled("base", false).join()
            lists.setEnabled("extra", true).join()
            assertNull(lists.addList("https://lists.test/own.txt"))
            assertEquals(1, lists.state.value.customListCount)
            lists.resetToDefaults()
            assertEquals(0, lists.state.value.customListCount)
            assertEquals(listOf("base"), lists.state.value.enabledLists.map { it.id })
            assertEquals(listOf("base"), lists.compiled.value!!.sources.map { it.list.id })
            assertTrue(lists.list("base")!!.isDefault)
            assertFalse(lists.list("extra")!!.isDefault)
        }
    }

    @Test
    fun demoListsLookRealAndNeverTouchTheNetwork() = runBlocking {
        Fixture().use { fixture ->
            val demo = FilterLists.demo(fixture.directory.file, fixture.store, fixture.scope)
            assertEquals(84792, demo.list("easylist")!!.ruleCount)
            assertTrue(demo.state.value.enabledLists.all { it.ruleCount > 0 && it.updatedAt != null })
            demo.seedDemo(mapOf("easylist" to FilterListState.Downloading, "easyprivacy" to FilterListState.Failed("The server didn’t respond."), "plowe-0" to FilterListState.Offline))!!.join()
            assertEquals(FilterListState.Downloading, demo.list("easylist")!!.state)
            assertTrue(demo.state.value.isOffline && demo.state.value.isUpdating)
            demo.updateNow()
            assertEquals(FilterListState.Downloading, demo.list("easylist")!!.state)
            assertNull(demo.addList("https://lists.example/neighbourhood.txt"))
            assertTrue(demo.state.value.lists.any { it.isCustom && it.ruleCount == 1240 })
            assertFalse(File(fixture.directory.file, "Lists").exists())
        }
    }

    @Test
    fun addressesAreCheckedBeforeAnythingIsFetched() {
        assertEquals(FilterListAddress.Validation.Invalid("Enter the list’s address."), FilterListAddress.validate("  "))
        assertEquals(FilterListError.InvalidAddress.message, (FilterListAddress.validate("ftp://x.test/a") as FilterListAddress.Validation.Invalid).message)
        assertNull(FilterListAddress.validate("https://localhost/list.txt").url)
        assertEquals("https://lists.test/a.txt", FilterListAddress.validate(" https://lists.test/a.txt ").url)
        assertNotNull(FilterListAddress.validate("http://lists.test/a.txt").url)
        assertTrue(FilterLists.looksLikeFilterList("0.0.0.0 ads.example\n"))
        assertFalse(FilterLists.looksLikeFilterList("<html><body>404</body></html>"))
        assertEquals("Neighbourhood", FilterLists.title("[Adblock Plus 2.0]\n! Title: Neighbourhood\n"))
    }

    private fun Fixture.storedLists(): String? = store.string(FilterLists.KEY_CUSTOM)

    private fun FilterLists.customIds(): List<String> = state.value.lists.filter { it.isCustom }.map { it.id }

    @Test
    fun anUnreadableStoredListHidesOnlyItselfAndKeepsItsPlaceThroughEveryEdit() = runBlocking {
        Fixture().use { fixture ->
            val future = """{"id":"future-1","ratio":0.10,"big":1e999,"source":{"kind":"ipfs"}}"""
            val wrongType = """{"id":42,"url":"https://lists.test/number.txt","title":"Number"}"""
            val wrongScheme = """{"id":"custom-future","url":"ipfs://lists.test/future.txt","title":"Future"}"""
            val first = """{"id":"custom-111111111111","url":"https://lists.test/first.txt","title":"First","extra":true}"""
            val second = """{"id":"custom-222222222222","url":"https://lists.test/second.txt","title":"Second"}"""
            fixture.store.setString(FilterLists.KEY_CUSTOM, "[$future, $first,42,$wrongType,$second,$wrongScheme,$first]")
            fixture.downloader.serve("https://lists.test/added.txt", "||added.example^")

            val lists = fixture.lists()
            assertEquals(listOf("custom-111111111111", "custom-222222222222"), lists.customIds())
            val added = lists.addCustomList("https://lists.test/added.txt").id
            assertEquals(listOf("custom-111111111111", "custom-222222222222", added), fixture.lists().customIds())
            assertTrue(fixture.storedLists()!!.startsWith("[$future,$first,42,$wrongType,$second,$wrongScheme,{"))

            for (id in lists.customIds()) lists.removeList(id).join()
            assertEquals("[$future,42,$wrongType,$wrongScheme]", fixture.storedLists())
        }
    }

    @Test
    fun storedTextThatIsNotAListIsKeptWhenAListIsAddedAndRemoved() = runBlocking {
        for (raw in listOf("nope", "{broken", """{"id":"a"}""", "\"text\"")) Fixture().use { fixture ->
            fixture.store.setString(FilterLists.KEY_CUSTOM, raw)
            fixture.downloader.serve("https://lists.test/a.txt", "||a.example^")
            val lists = fixture.lists()
            assertEquals(0, lists.state.value.customListCount)
            val added = lists.addCustomList("https://lists.test/a.txt").id
            assertEquals(listOf(added), fixture.lists().customIds())
            lists.removeList(added).join()
            assertEquals(listOf(raw), fixture.store.strings(FilterLists.KEY_CUSTOM))
        }
    }

    @Test
    fun addingOrRemovingAListTakesItsUnreadableCopyAlongAndRestoringDefaultsLeavesNothing() = runBlocking {
        Fixture().use { fixture ->
            val address = "https://lists.test/a.txt"
            val id = "custom-" + FilterLists.hash(address).take(12)
            val damaged = """{"id":"$id","url":"$address","title":{}}"""
            val other = """{"id":"custom-222222222222","format":2}"""
            val outside = """{"id":"../kept","format":2}"""
            fixture.store.setString(FilterLists.KEY_CUSTOM, "[$damaged,$other,$outside]")
            fixture.downloader.serve(address, "||a.example^")
            assertEquals(id, fixture.lists().addCustomList(address).id)
            assertTrue(fixture.storedLists()!!.startsWith("[$other,$outside,{"))

            fixture.store.setString(FilterLists.KEY_CUSTOM, """[{"id":"$id","url":"$address","title":"A"},$damaged,$other,$outside]""")
            val lists = fixture.lists()
            lists.removeList(id).join()
            assertEquals("[$other,$outside]", fixture.storedLists())

            val kept = File(fixture.directory.file, "kept.txt").apply { writeText("kept") }
            val left = lists.sourceFile("custom-222222222222").apply { writeText("||b.example^") }
            lists.resetToDefaults()
            assertEquals("[]", fixture.storedLists())
            assertFalse(left.exists())
            assertTrue(kept.exists())
        }
    }

    @Test
    fun aStoredEntryWithABuiltInIdNeverCostsTheBuiltInListItsRules() = runBlocking {
        for (entry in listOf("""{"id":"base","format":2}""", """{"id":"base","url":"https://lists.test/other.txt","title":"Other"}""")) {
            Fixture(FilterListCatalog("test", listOf(Fixture.entry("base")))).use { fixture ->
                fixture.downloader.serve("https://lists.test/base.txt", "||base.example^")
                fixture.store.setString(FilterLists.KEY_CUSTOM, "[$entry]")
                val lists = fixture.lists()
                lists.updateNow()
                assertEquals(0, lists.state.value.customListCount)
                lists.resetToDefaults()
                assertEquals("[]", fixture.storedLists())
                assertTrue(lists.sourceFile("base").isFile)
                assertEquals(listOf("base"), lists.compiled.value!!.sources.map { it.list.id })
            }
        }
    }

    @Test
    fun theSameListAddedTwiceAtOnceIsStoredOnce() = runBlocking {
        Fixture().use { fixture ->
            val address = "https://lists.test/a.txt"
            fixture.downloader.serve(address, "||a.example^")
            val lists = fixture.lists()
            var first: String? = "not added"
            fixture.downloader.beforeReply = { first = lists.addList(address) }
            assertEquals(FilterListError.AlreadyAdded.message, lists.addList(address))
            assertNull(first)
            assertEquals(1, fixture.lists().state.value.customListCount)
        }
    }

    @Test
    fun sourceSavedBeforeCancelledMultiListDownloadRebuildsOnNext304Refresh() = runBlocking {
        val entries = listOf(Fixture.entry("alpha", updateAfter = 5), Fixture.entry("beta", updateAfter = 5))
        Fixture(FilterListCatalog("test", entries)).use { fixture ->
            fixture.downloader.serve("https://lists.test/alpha.txt", "||alpha-v1.example^", etag = "\"a1\"")
            fixture.downloader.serve("https://lists.test/beta.txt", "||beta-v1.example^", etag = "\"b1\"")
            val lists = fixture.lists()
            lists.updateIfNeeded(fixture.clock.now)
            val initial = FilterEngine.build(lists.compiled.value!!.sources)
            assertTrue(initial.blocks("https://alpha-v1.example/ad.js", "https://a.test/"))
            assertFalse(initial.blocks("https://alpha-v2.example/ad.js", "https://a.test/"))

            fixture.clock.advanceDays(6.0)
            fixture.downloader.serve("https://lists.test/alpha.txt", "||alpha-v2.example^", etag = "\"a2\"")
            val betaStarted = CompletableDeferred<Unit>()
            fixture.downloader.beforeReply = {
                fixture.downloader.beforeReply = {
                    betaStarted.complete(Unit)
                    CompletableDeferred<Unit>().await()
                }
            }
            val cancelled = launch { lists.updateIfNeeded(fixture.clock.now) }
            betaStarted.await()
            cancelled.cancelAndJoin()

            assertEquals("||alpha-v2.example^", lists.sourceFile("alpha").readText())
            val stillOld = FilterEngine.build(lists.compiled.value!!.sources)
            assertTrue(stillOld.blocks("https://alpha-v1.example/ad.js", "https://a.test/"))
            assertFalse(stillOld.blocks("https://alpha-v2.example/ad.js", "https://a.test/"))

            lists.updateIfNeeded(fixture.clock.now)
            val rebuilt = FilterEngine.build(lists.compiled.value!!.sources)
            assertTrue(rebuilt.blocks("https://alpha-v2.example/ad.js", "https://a.test/"))
            assertFalse(rebuilt.blocks("https://alpha-v1.example/ad.js", "https://a.test/"))
        }
    }
}
