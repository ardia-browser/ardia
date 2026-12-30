package com.ardia.android.system

import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class SystemSearchIndexTest {
    private fun fingerprints(vararg entries: Pair<String, String>): Map<String, String> =
        SystemIndexDiff.fingerprints(entries.map { it.first to it.second.split(" ") })

    @Test
    fun firstRunResetsAndIndexesEverything() {
        val current = fingerprints("a" to "Alpha https://a.example", "b" to "Beta https://b.example")
        val change = SystemIndexDiff.change(null, current)
        assertTrue(change.resetsIndex)
        assertEquals(listOf("a", "b"), change.indexed)
        assertEquals(emptyList<String>(), change.removed)
        assertFalse(change.isEmpty)
    }

    @Test
    fun unchangedIndexIsEmpty() {
        val current = fingerprints("a" to "Alpha https://a.example")
        val change = SystemIndexDiff.change(current, current)
        assertTrue(change.isEmpty)
    }

    @Test
    fun onlyChangedEntriesReindexAndRemovedOnesDelete() {
        val previous = fingerprints("a" to "Alpha https://a.example", "b" to "Beta https://b.example", "c" to "Gamma https://c.example")
        val current = fingerprints("a" to "Alpha https://a.example", "b" to "Beta Two https://b.example", "d" to "Delta https://d.example")
        val change = SystemIndexDiff.change(previous, current)
        assertEquals(listOf("b", "d"), change.indexed)
        assertEquals(listOf("c"), change.removed)
        assertFalse(change.resetsIndex)
    }

    @Test
    fun savedFingerprintsDropFailedPutsAndKeepFailedRemovals() {
        val previous = mapOf("a" to "ha", "b" to "hb", "c" to "hc")
        val current = mapOf("a" to "ha", "b" to "hb2", "d" to "hd")
        val saved = SystemIndexDiff.savedFingerprints(previous, current, indexed = listOf("b", "d"), putSucceeded = setOf("b"), removeFailed = listOf("c"))
        assertEquals(mapOf("a" to "ha", "b" to "hb2", "c" to "hc"), saved)
    }

    @Test
    fun savedFingerprintsKeepPreviousHashForFailedReplacements() {
        val previous = mapOf("a" to "ha", "b" to "hb")
        val current = mapOf("a" to "ha", "b" to "hb2", "c" to "hc")
        val saved = SystemIndexDiff.savedFingerprints(previous, current, indexed = listOf("b", "c"), putSucceeded = emptySet(), removeFailed = emptyList())
        assertEquals(mapOf("a" to "ha", "b" to "hb"), saved)
    }

    @Test
    fun savedFingerprintsAfterResetKeepOnlySucceeded() {
        val saved = SystemIndexDiff.savedFingerprints(null, mapOf("a" to "ha"), listOf("a"), emptySet(), emptyList())
        assertTrue(saved.isEmpty())
    }

    @Test
    fun forgetDeletionsStayWithinTheTimeoutBudget() {
        val source = java.io.File("src/main/kotlin/com/ardia/android/system/AppSearchIndexer.kt").readText().replace("\r\n", "\n")
        val forgets = source.substringAfter("suspend fun forgetTabs()").substringBefore("private suspend fun reindexTabs")
        assertFalse("NonCancellable" in forgets)
        assertTrue("withTimeoutOrNull(FORGET_TIMEOUT_MS)" in forgets)
    }

    @Test
    fun putsAreSavedBeforeRemovalsRun() {
        val source = java.io.File("src/main/kotlin/com/ardia/android/system/AppSearchIndexer.kt").readText().replace("\r\n", "\n")
        val apply = source.substringAfter("private suspend fun applyChange").substringBefore("private fun document")
        val firstSave = apply.indexOf("putSucceeded, emptyList())")
        val removal = apply.indexOf("removeAsync(RemoveByDocumentIdRequest")
        assertTrue(firstSave >= 0 && removal > firstSave)
        assertTrue("backendHistoryKeyFor" in source)
    }

    @Test
    fun forgetClearsEveryPreviouslyUsedBackend() {
        val source = java.io.File("src/main/kotlin/com/ardia/android/system/AppSearchIndexer.kt").readText().replace("\r\n", "\n")
        assertTrue("deleteFromEveryBackend(listOf(KEY_TABS), listOf(TAB_TYPE))" in source)
        assertTrue("createSessionFor(backend, rememberBackend = false)" in source)
    }

    @Test
    fun backendIsTrackedPerSchema() {
        val source = java.io.File("src/main/kotlin/com/ardia/android/system/AppSearchIndexer.kt").readText().replace("\r\n", "\n")
        assertTrue("backendKeyFor(key)" in source)
        assertFalse("prefs.getString(BACKEND_KEY, null) != backend" in source)
    }

    @Test
    fun forgetWaitsForInFlightMutationsBeforeDecidingTheIndexIsEmpty() {
        val source = java.io.File("src/main/kotlin/com/ardia/android/system/AppSearchIndexer.kt").readText().replace("\r\n", "\n")
        val forgetTabs = source.substringAfter("suspend fun forgetTabs()").substringBefore("suspend fun forgetAll()")
        val lock = forgetTabs.indexOf("mutationLock.withLock")
        val recorded = forgetTabs.indexOf("prefs.getString(KEY_TABS, null)")
        assertTrue(lock >= 0 && recorded > lock)
    }

    @Test
    fun fingerprintsAreStableAndPartSensitive() {
        val first = SystemIndexDiff.fingerprint(listOf("Title", "https://x.example"))
        assertEquals(first, SystemIndexDiff.fingerprint(listOf("Title", "https://x.example")))
        assertFalse(first == SystemIndexDiff.fingerprint(listOf("Other", "https://x.example")))
        assertFalse(first == SystemIndexDiff.fingerprint(listOf("Title", "https://y.example")))
        assertEquals(16, first.length)
    }

    @Test
    fun fingerprintsDedupeFirstWinsAndCapAtTheLimit() {
        val entries = (0 until 1_500).map { "id$it" to listOf("t$it", "https://x.example/$it") } +
            listOf("id0" to listOf("changed", "https://other.example"))
        val values = SystemIndexDiff.fingerprints(entries)
        assertEquals(SystemIndexDiff.LIMIT, values.size)
        assertEquals(
            SystemIndexDiff.fingerprint(listOf("t0", "https://x.example/0")),
            values["id0"],
        )
    }

    @Test
    fun encodeDecodeRoundTrips() {
        val values = mapOf("b-tab" to "0123abcd", "a_tab" to "fedc4567")
        assertEquals(values, SystemIndexDiff.decode(SystemIndexDiff.encode(values)))
        assertEquals("", SystemIndexDiff.encode(emptyMap()))
        assertNull(SystemIndexDiff.decode(""))
    }

    @Test
    fun decodeRejectsGarbageAndOversizedStores() {
        assertNull(SystemIndexDiff.decode(null))
        assertEquals(emptyMap<String, String>(), SystemIndexDiff.decode("no-equals-sign"))
        val huge = (0 until 1_001).joinToString(";") { "id$it=hash$it" }
        assertNull(SystemIndexDiff.decode(huge))
        val atLimit = (0 until 1_000).joinToString(";") { "id$it=hash$it" }
        assertEquals(1_000, SystemIndexDiff.decode(atLimit)?.size)
    }

    @Test
    fun heavyChurnStaysMinimal() {
        var previous: Map<String, String>? = null
        var totalIndexed = 0
        var totalRemoved = 0
        for (round in 0 until 200) {
            val entries = (0 until 50).map { slot ->
                val id = "tab-${slot % 40}"
                id to listOf("title-$round-$slot", "https://example.com/$slot")
            }
            val current = SystemIndexDiff.fingerprints(entries)
            val change = SystemIndexDiff.change(previous, current)
            totalIndexed += change.indexed.size
            totalRemoved += change.removed.size
            previous = current
        }
        assertEquals(40, previous?.size)
        assertTrue("indexed=$totalIndexed removed=$totalRemoved", totalRemoved <= totalIndexed)
    }
}
