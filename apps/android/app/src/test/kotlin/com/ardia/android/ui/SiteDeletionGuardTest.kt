package com.ardia.android.ui

import java.io.File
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
}
