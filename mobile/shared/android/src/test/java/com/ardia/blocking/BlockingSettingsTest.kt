package com.ardia.blocking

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

    private fun JSONObject.hosts(key: String) = getJSONArray(key).let { list -> List(list.length(), list::getString) }

    @Test
    fun blockingIsOffOnlyForTheSiteItWasTurnedOffOn() {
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
    fun aSiteCoversOnlyItselfWhenThePublicSuffixListCannotBeRead() {
        val broken = object : InputStream() {
            override fun read(): Int = throw IOException("unreadable")
        }
        val whole = PublicSuffixes::class.java.getResourceAsStream("/com/ardia/blocking/public_suffix_list.dat")!!
            .bufferedReader(Charsets.UTF_8).use { it.readText() }
        val withoutNewline = whole.trimEnd('\r', '\n')
        val cutLastRule = withoutNewline.dropLast(1)
        assertEquals(PublicSuffixes.RULE_COUNT, cutLastRule.lineSequence().map(String::trim).count { it.isNotEmpty() && !it.startsWith("//") })
        val lists = mapOf(
            "missing" to null,
            "broken" to broken,
            "empty" to "".byteInputStream(),
            "cut" to "com\nexample.com\n".byteInputStream(),
            "no-trailing-newline" to withoutNewline.byteInputStream(),
            "cut-last-rule" to cutLastRule.byteInputStream(),
            "garbled" to ("com\n".repeat(PublicSuffixes.RULE_COUNT - 1).toByteArray() + 0xFF.toByte()).inputStream(),
        )
        val rows = JSONArray(sharedTable("site-coverage"))
        for ((name, list) in lists) {
            val failures = mutableListOf<Exception>()
            val unread = PublicSuffixes.read(list, failures::add)
            assertEquals(name, 1, failures.size)
            fun blocks(host: String, stored: String): Boolean {
                val settings = BlockingSettings(InMemoryBlockingStore()).apply { setExempt(stored, true) }
                return !settings.snapshot.isExempt(RequestContext { unread }.apply { loadHost(host) }, isPrivate = false)
            }
            for (row in List(rows.length(), rows::getJSONObject)) for (stored in row.hosts("stored")) {
                assertFalse("$name $stored", blocks(BlockingSettings.normalize(stored), stored))
                for (host in row.hosts("on")) assertTrue("$name $stored $host", blocks(host, stored))
            }
            assertFalse(name, blocks("www.example.com", "example.com"))
            assertTrue(name, blocks("news.example.com", "example.com"))
            fun party(request: String, page: String) = RequestContext { unread }.apply {
                loadRequest("https://$request/x.js")
                loadPage("https://$page/", isMainFrame = false)
            }.thirdParty()
            assertEquals(name, Party.THIRD, party("a.co.uk", "b.co.uk"))
            assertEquals(name, Party.FIRST, party("a.co.uk", "a.co.uk"))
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

    private fun ContentBlocker.blocksAfterPrivateCheck(url: String, page: String, isPrivate: Boolean) =
        blocks(url, page, false, type = null, isPrivate = isPrivate)
}
