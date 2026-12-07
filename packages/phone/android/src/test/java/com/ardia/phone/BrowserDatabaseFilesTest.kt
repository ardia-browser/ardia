package com.ardia.phone

import java.io.File
import java.nio.file.Files
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test

class BrowserDatabaseFilesTest {
    @Test
    fun aCorruptDatabaseIsSetAsideWithItsLogAndNothingOutsideTheFolderIsTouched() {
        val folder = Files.createTempDirectory("sqlite").toFile().apply { deleteOnExit() }
        for (name in listOf("browser.db", "browser.db-wal", "browser.db-shm")) File(folder, name).writeText(name)
        assertFalse(BrowserDatabaseFiles.setAside(folder, "../browser.db", "1"))
        assertFalse(BrowserDatabaseFiles.setAside(folder, "browser.db", "../1"))
        assertTrue(BrowserDatabaseFiles.setAside(folder, "browser.db", "42"))
        assertEquals(listOf("browser.db.corrupt-42", "browser.db.corrupt-42-shm", "browser.db.corrupt-42-wal"), folder.list()!!.sorted())
        assertFalse(BrowserDatabaseFiles.setAside(folder, "browser.db", "43"))
    }
}
