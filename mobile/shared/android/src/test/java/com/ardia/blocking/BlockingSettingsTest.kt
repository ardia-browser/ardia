package com.ardia.blocking

import java.io.File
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

    @Test
    fun hostsNameSitesAsTheSharedCoreDoes() {
        val table = File(System.getProperty("ardia.phonePackage"), "../../crates/browsing/tests/vectors/site-spellings.json")
        val spellings = JSONObject(table.readText())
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
