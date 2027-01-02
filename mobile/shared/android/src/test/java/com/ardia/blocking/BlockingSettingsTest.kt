package com.ardia.blocking

import java.io.ByteArrayInputStream
import java.io.File
import java.io.IOException
import java.io.InputStream
import org.json.JSONArray
import org.json.JSONObject
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BlockingSettingsTest {
    @Test
    fun exemptionsPersistAndCoverSubdomains() {
        val store = InMemoryBlockingStore()
        val settings = BlockingSettings(store)
        assertTrue(settings.blocksAds && settings.blocksTrackers && settings.hidesCookieBanners)
        settings.setExempt("WWW.Example.com", true)
        settings.blocksTrackers = false
        val reloaded = BlockingSettings(store)
        assertEquals(setOf("example.com"), reloaded.exemptHosts)
        assertTrue(reloaded.isExempt("example.com"))
        assertTrue(reloaded.isExempt("news.example.com"))
        assertTrue(reloaded.isExempt("www.example.com"))
        assertFalse(reloaded.isExempt("notexample.com"))
        assertFalse(reloaded.isExempt("com"))
        assertFalse(reloaded.isEnabled(BlockingCategory.TRACKERS))
        assertEquals(reloaded.state.value.blocksTrackers, false)
        reloaded.setExempt("example.com", false)
        assertFalse(BlockingSettings(store).isExempt("news.example.com"))
    }

    private fun sharedTable(name: String): String =
        File(System.getProperty("ardia.phonePackage"), "../../crates/browsing/tests/vectors/$name.json").readText()

    @Test
    fun blockingIsOffOnlyForTheSiteItWasTurnedOffOn() {
        assertTrue(PublicSuffixes.shared.isLoaded)
        fun JSONObject.hosts(key: String) = getJSONArray(key).let { list -> List(list.length(), list::getString) }
        val rows = JSONArray(sharedTable("site-coverage"))
        assertTrue(rows.length() > 8)
        for (row in List(rows.length(), rows::getJSONObject)) for (stored in row.hosts("stored")) for (isPrivate in listOf(false, true)) {
            val store = InMemoryBlockingStore()
            if (!isPrivate) store.setStrings(BlockingSettings.KEY_EXEMPT, listOf(stored))
            val settings = BlockingSettings(store)
            if (isPrivate) settings.setExempt(stored, exempt = true, isPrivate = true)
            fun check(host: String, exempt: Boolean) {
                val page = RequestContext().apply { loadHost(host) }
                assertEquals("$stored $host", exempt, settings.isExempt(host, isPrivate))
                assertEquals("$stored $host as a page", exempt, settings.snapshot.isExempt(page, isPrivate))
            }
            row.hosts("off").forEach { check(it, exempt = true) }
            row.hosts("on").forEach { check(it, exempt = false) }
            settings.setExempt(row.hosts("off").first(), exempt = false, isPrivate)
            row.hosts("off").forEach { check(it, exempt = false) }
        }
    }

    @Test
    fun aSiteCoversItsSubdomainsHoweverManyLabelsTheyHave() {
        val settings = BlockingSettings(InMemoryBlockingStore()).apply { setExempt("example.com", true) }
        for (labels in 1..121) {
            assertTrue("$labels labels", settings.isExempt("a.".repeat(labels) + "example.com"))
            assertFalse("$labels labels", settings.isExempt("a.".repeat(labels) + "example.org"))
        }
    }

    @Test
    fun hostsNameSitesAsTheSharedCoreDoes() {
        val spellings = JSONObject(sharedTable("site-spellings"))
        val sites = spellings.keys().asSequence().associateWith(spellings::getString).filterValues { it.isNotEmpty() }
        assertTrue(sites.size > 10)
        for ((host, site) in sites) assertEquals(host, site, BlockingSettings.normalize(host))
    }

    @Test
    fun aSiteStoredUnderAnotherSpellingIsExemptAndCanBeBlockedAgain() {
        for (stored in listOf("www.example.com", "WWW.www.Example.com.")) {
            val store = InMemoryBlockingStore().apply { setStrings(BlockingSettings.KEY_EXEMPT, listOf(stored, "b.example")) }
            val settings = BlockingSettings(store)
            assertEquals(setOf("example.com", "b.example"), settings.exemptHosts)
            assertTrue(stored, settings.isExempt("example.com"))
            settings.setExempt(stored, false)
            assertFalse(stored, settings.isExempt("example.com"))
            assertEquals(listOf("b.example"), store.strings(BlockingSettings.KEY_EXEMPT))
        }
    }

    @Test
    fun savingAndLoadingNeverTurnsAHostIntoAnotherSite() {
        var hosts = listOf("")
        repeat(7) {
            hosts = hosts.flatMap { host -> listOf("www", "a", ".", " ").map { host + it } }
            for (host in hosts) BlockingSettings.normalize(host).let { assertEquals(host, it, BlockingSettings.normalize(it)) }
        }
        val store = InMemoryBlockingStore().apply { setStrings(BlockingSettings.KEY_EXEMPT, listOf("www..example.com", "b.example")) }
        BlockingSettings(store).setExempt("b.example", false)
        assertFalse(BlockingSettings(store).isExempt("example.com"))
    }

    @Test
    fun incognitoChangesStayInMemoryAndEndWithPrivateBrowsing() {
        val store = InMemoryBlockingStore()
        val blocking = BlockingSettings(store)
        blocking.setExempt("trusted.example", true)
        blocking.setExempt("secret.example", true, isPrivate = true)
        blocking.setExempt("trusted.example", false, isPrivate = true)
        assertTrue(blocking.isExempt("secret.example", isPrivate = true) && !blocking.isExempt("secret.example"))
        assertTrue(!blocking.isExempt("trusted.example", isPrivate = true) && blocking.isExempt("trusted.example"))
        assertEquals(setOf("trusted.example"), BlockingSettings(store).exemptHosts)
        blocking.endPrivateBrowsing()
        assertTrue(!blocking.isExempt("secret.example", isPrivate = true) && blocking.isExempt("trusted.example", isPrivate = true))
    }

    @Test
    fun theRequestPathSeesTheSameExemptionsAsTheSettings() {
        val settings = BlockingSettings(InMemoryBlockingStore())
        val lists = Fixture().use { it.lists() }
        val blocker = ContentBlocker(settings, lists)
        val ad = "https://securepubads.g.doubleclick.net/gpt.js"
        assertTrue(blocker.blocks(ad, "https://news.example.com/story", false))
        settings.setExempt("example.com", true)
        assertFalse(blocker.blocks(ad, "https://news.example.com/story", false))
        assertFalse(blocker.blocksAfterPrivateCheck(ad, "https://news.example.com/story", isPrivate = true))
        settings.setExempt("news.example.com", false, isPrivate = true)
        assertTrue(blocker.blocksAfterPrivateCheck(ad, "https://news.example.com/story", isPrivate = true))
        assertFalse(blocker.blocks(ad, "https://news.example.com/story", false))
        settings.endPrivateBrowsing()
        assertFalse(blocker.blocksAfterPrivateCheck(ad, "https://news.example.com/story", isPrivate = true))
        settings.setExempt("example.com", false)
        settings.blocksAds = false
        assertFalse(blocker.blocks(ad, "https://news.example.com/story", false))
        settings.blocksAds = true
        assertTrue(blocker.blocks(ad, "https://news.example.com/story", false))
    }

    @Test
    fun unreadablePublicSuffixListLogsAndFailsSafe() {
        val throwingStream = {
            object : InputStream() {
                override fun read(): Int = throw IOException("disk error")
            }
        }
        val midStreamFailure = {
            val prefix = "co.uk\n".toByteArray(Charsets.UTF_8)
            object : InputStream() {
                private var offset = 0
                override fun read(): Int {
                    if (offset < prefix.size) return prefix[offset++].toInt() and 0xFF
                    throw IOException("truncated")
                }
            }
        }
        val inputs = listOf(
            { null },
            throwingStream,
            midStreamFailure,
            { ByteArrayInputStream("// comments only\n   \n".toByteArray(Charsets.UTF_8)) },
        )
        for (source in inputs) {
            val failures = mutableListOf<String>()
            val suffixes = PublicSuffixes.load(source()) { failures.add(it) }
            assertFalse(suffixes.isLoaded)
            assertEquals(1, failures.size)
            assertTrue(failures[0].isNotEmpty())
            for (name in listOf("co.uk", "gov.uk", "github.io", "example.com")) {
                val hashes = longArrayOf(HostHash.of(name), HostHash.of(name.substringAfter('.')))
                assertTrue(name, suffixes.isSuffix(hashes, 0, hashes.size))
            }
            assertEquals("a.co.uk", suffixes.registrableDomain("a.co.uk"))
            assertEquals("b.co.uk", suffixes.registrableDomain("b.co.uk"))
            val request = RequestContext().apply {
                loadRequest("https://a.co.uk/script.js")
                loadPage("https://b.co.uk/", isMainFrame = false)
            }
            assertEquals(Party.THIRD, request.thirdParty(suffixes))
            for ((stored, sub) in listOf("co.uk" to "bbc.co.uk", "gov.uk" to "example.gov.uk", "github.io" to "someone.github.io", "example.com" to "news.example.com")) {
                val settings = BlockingSettings(InMemoryBlockingStore()).apply { setExempt(stored, true) }
                assertTrue("$stored exact", settings.isExempt(stored, isPrivate = false, suffixes = suffixes))
                assertFalse("$stored subdomain $sub", settings.isExempt(sub, isPrivate = false, suffixes = suffixes))
                val page = RequestContext().apply { loadHost(sub) }
                assertFalse("$stored page $sub", settings.snapshot.isExempt(page, isPrivate = false, suffixes = suffixes))
            }
        }
    }

    private fun ContentBlocker.blocksAfterPrivateCheck(url: String, page: String, isPrivate: Boolean) =
        blocks(url, page, false, type = null, isPrivate = isPrivate)
}
