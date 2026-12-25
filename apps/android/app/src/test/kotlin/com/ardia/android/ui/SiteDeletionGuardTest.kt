package com.ardia.android.ui

import com.ardia.mobile.Core
import com.ardia.mobile.CoreConfig
import com.ardia.mobile.Transition
import com.ardia.mobile.VisitInput
import java.io.File
import java.nio.file.Files
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test

class SiteDeletionGuardTest {
    @Test
    fun onlySyncDeletesHistoryByExactAddress() {
        val sources = File("src/main/kotlin")
        val callers = sources.walk().filter { it.extension == "kt" && "deleteUrls(" in it.readText() }.map { it.name }.toList()
        assertEquals("deleteUrls takes only these exact addresses. For a whole site, call history.deleteSite.", listOf("AndroidSync.kt"), callers)
    }

    @Test
    fun deletingAllVisitsToASiteDeletesTheSite() {
        val library = File("src/main/kotlin/com/ardia/android/ui/Library.kt").readText()
        val item = library.substringAfter("\"Delete All Visits to This Site\"", "").substringBefore("})")
        assertTrue("\"Delete All Visits to This Site\" must call history.deleteSite.", "history.deleteSite(entry.url)" in item)
    }

    @Test
    fun aSiteDeletionTakesExactlyTheRowsThatShowTheSameHost() = runBlocking<Unit> {
        val pages = listOf(
            "https://news.example/", "http://www.news.example/a?b#c", "https://www.www.news.example/", "https://news.example:8443/",
            "https://NEWS.example./", "https://me:secret@news.example/", "https://news.example\\@evil.example/", "https://evil.example\\@news.example/",
            "https://news.example@evil.example/", "https://mail.news.example/", "https://evil.example/https://news.example/",
            "https://[::1]:8080/", "http://[::1]/", "http://localhost:3000/", "http://localhost:4000/", "https://www.example/", "https://example/",
        )
        val folder = Files.createTempDirectory("site-deletion").toFile()
        val core = Core.open(CoreConfig(dataDir = folder.path, appGroupDir = null, legacyExpoDb = null, workerThreads = 2u, checkIntegrity = false))
        try {
            val history = core.history()
            for (held in pages) {
                pages.forEachIndexed { at, url -> history.recordVisit(VisitInput(url, "", Transition.LINK, null, at + 1L, isPrivate = false))!! }
                history.deleteSite(held)
                val left = history.days(null, "", 200u, 0).days.flatMap { it.visits }.map { it.url }.toSet()
                assertEquals("after deleting the site of $held", pages.filter { shownHost(it) != shownHost(held) }.toSet(), left)
                history.clear()
            }
        } finally {
            core.shutdown()
            folder.deleteRecursively()
        }
    }
}
