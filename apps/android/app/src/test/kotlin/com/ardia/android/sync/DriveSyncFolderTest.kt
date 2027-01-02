package com.ardia.android.sync

import com.ardia.sync.driveServer
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test

class DriveSyncFolderTest {
    private val chain = "a".repeat(26)
    private val scope = "b".repeat(26)
    private val file = "c".repeat(26)

    @Test
    fun folderListingGetsAFreshBudgetAfterTheCycleDeadline() = driveServer { fake ->
        var now = 0L
        val drive = fake.client(nanoTime = { now })
        val folder = DriveSyncFolder(drive, null) { true }
        folder.resume()
        now = 30_000_000_000L
        fake.answer(200, """{"files":[]}""")
        val entries = folder.list("")
        assertEquals(0, entries.size)
        assertEquals(listOf("GET"), fake.methods)
    }

    @Test
    fun rootAndTagPathsSplit() {
        assertEquals(emptyList<String>(), DriveSyncFolder.parts(""))
        assertEquals(listOf(chain), DriveSyncFolder.parts(chain))
        assertEquals(listOf(chain, scope, "$file.nns"), DriveSyncFolder.parts("$chain/$scope/$file.nns"))
    }

    @Test
    fun pathsOutsideTheLayoutAreRefused() {
        assertNull(DriveSyncFolder.parts("../$chain"))
        assertNull(DriveSyncFolder.parts("$chain/notatag"))
        assertNull(DriveSyncFolder.parts("$chain/$scope/$file.nns/extra"))
        assertNull(DriveSyncFolder.parts(".DS_Store"))
    }

    @Test
    fun onlySealedFilesAreFiles() {
        assertTrue(DriveSyncFolder.isFile(listOf(chain, scope, "$file.nns")))
        assertFalse(DriveSyncFolder.isFile(listOf(chain, scope, ".$file.nns.icloud")))
        assertFalse(DriveSyncFolder.isFile(listOf(chain, scope, "$file.txt")))
        assertFalse(DriveSyncFolder.isFile(listOf(chain, scope)))
    }

    @Test
    fun driveIdentityMatchesTheExpoApp() {
        assertEquals("drive:abc", SyncLocation.Drive("abc").identity)
        assertEquals("Google Drive", SyncLocation.Drive("abc").name)
    }
}
