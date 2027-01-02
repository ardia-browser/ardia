package com.ardia.android.sync

import android.provider.DocumentsContract
import com.ardia.mobile.SyncFolderException
import java.io.File
import java.io.FileNotFoundException
import java.nio.file.Files
import java.util.concurrent.CountDownLatch
import java.util.concurrent.atomic.AtomicInteger
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertThrows
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class LeftoversTest {
    private val device = Files.createTempDirectory("leftovers").toFile()
    private val sealed = ByteArray(3000) { (it * 7).toByte() }
    private val tree = DocumentsContract.buildTreeDocumentUri(NEXTCLOUD, UploadingFolder.ROOT).toString()
    private var clock = 1_000_000L
    private var tries = 0

    @After
    fun removeFiles() {
        device.deleteRecursively()
    }

    private fun cloud(): UploadingFolder.Cloud {
        device.listFiles()?.forEach { it.deleteRecursively() }
        return UploadingFolder.Cloud(File(device, "cloud").apply { mkdirs() }, 1, 1, true).also { UploadingFolder.open(NEXTCLOUD, it) }
    }

    private fun saved() = Leftovers(File(device, "leftovers.json"))

    private fun folder(leftovers: Leftovers = saved(), timeoutMs: Long = DocumentSyncFolder.DEFAULT_TIMEOUT_MS) =
        DocumentSyncFolder(RuntimeEnvironment.getApplication().contentResolver, SyncFolderPlace(tree, null, "Sync"), timeoutMs, now = { clock }, pause = {}, leftovers = leftovers)

    private fun refuses(cloud: UploadingFolder.Cloud, times: Int, how: () -> Exception = { FileNotFoundException("offline") }) {
        tries = 0
        cloud.removing = { if (++tries <= times) throw how() }
    }

    private fun failHalfway(cloud: UploadingFolder.Cloud, folder: DocumentSyncFolder) {
        cloud.failsToWrite = true
        assertThrows(SyncFolderException.Unavailable::class.java) { folder.write("scope.nns", sealed) }
        cloud.failsToWrite = false
        awaitWorkers()
    }

    private fun stopWhileCreating(cloud: UploadingFolder.Cloud, folder: DocumentSyncFolder) {
        cloud.creating = { folder.cancelAll() }
        assertThrows(SyncFolderException.TimedOut::class.java) { folder.write("scope.nns", sealed) }
        cloud.creating = {}
        awaitWorkers()
        folder.resume()
    }

    @Test
    fun anUnfinishedFileIsHiddenAndRemovedOnceTheFolderLetsIt() {
        val ways = listOf(::failHalfway, ::stopWhileCreating)
        val refusals = listOf<() -> Exception>({ FileNotFoundException("offline") }, { IllegalStateException("not deleted") })
        for ((way, fail) in ways.withIndex()) for ((kind, how) in refusals.withIndex()) for (times in 1..4) for (restarts in listOf(false, true)) {
            val case = "way $way, refusal $kind, $times times, restarts $restarts"
            val cloud = cloud()
            cloud.create("other.nns")
            var folder = folder()
            refuses(cloud, times, how)
            fail(cloud, folder)
            assertTrue(case, "scope.nns" in cloud.server)
            for (round in 1..times) {
                if (restarts) folder = folder()
                clock += Leftovers.REMOVE_AGAIN_MS
                assertTrue(case, "scope.nns" in cloud.server)
                assertEquals(case, listOf("other.nns"), folder.list("").map { it.name })
            }
            assertEquals(case, setOf("other.nns"), cloud.server.keys)
            assertEquals(case, times + 1, tries)
            clock += Leftovers.REMOVE_AGAIN_MS
            assertEquals(case, listOf("other.nns"), folder.list("").map { it.name })
            assertEquals(case, times + 1, tries)
            assertFalse(case, File(device, "leftovers.json").exists())
        }
    }

    @Test
    fun aFileThatCanNeverBeRemovedDoesNotHoldUpTheOthers() {
        for (restarts in listOf(false, true)) {
            val cloud = cloud()
            var folder = folder()
            for (name in listOf("a.nns", "b.nns", "c.nns")) saved().add(Leftovers.Entry(tree, UploadingFolder.ROOT, cloud.create(name), name))
            val stuck = cloud.names.entries.first { it.value == "a.nns" }.key
            cloud.removing = { if (it == stuck) throw FileNotFoundException("never") }
            repeat(3) {
                if (restarts || it == 0) folder = folder()
                clock += Leftovers.REMOVE_AGAIN_MS
                assertTrue(folder.list("").isEmpty())
            }
            assertEquals(setOf("a.nns"), cloud.server.keys)
            assertEquals(listOf("a.nns"), saved().of(tree, UploadingFolder.ROOT).map { it.name })
        }
    }

    @Test
    fun aListThatWasCutShortForgetsNothing() {
        val cloud = cloud()
        for (n in 1..20_000) cloud.create("file-$n")
        saved().add(Leftovers.Entry(tree, UploadingFolder.ROOT, cloud.create("scope.nns"), "scope.nns"))
        folder().list("")
        assertEquals(listOf("scope.nns"), saved().of(tree, UploadingFolder.ROOT).map { it.name })
    }

    @Test
    fun whatCouldNotBeSavedOrReadIsNotLost() {
        cloud()
        val file = File(device, "leftovers.json")
        val names = { saved().of(tree, UploadingFolder.ROOT).map { it.name } }
        val leftovers = saved()
        leftovers.of(tree, UploadingFolder.ROOT)
        File(file, "in the way").mkdirs()
        leftovers.add(Leftovers.Entry(tree, UploadingFolder.ROOT, "account/1", "first.nns"))
        val unread = saved()
        unread.add(Leftovers.Entry(tree, UploadingFolder.ROOT, "account/2", "second.nns"))
        file.deleteRecursively()
        leftovers.of(tree, UploadingFolder.ROOT)
        assertEquals(listOf("first.nns"), names())
        unread.of(tree, UploadingFolder.ROOT)
        assertEquals(listOf("first.nns", "second.nns"), names())
        File(device, "elsewhere").also { file.renameTo(it) }
        File(file, "in the way").mkdirs()
        unread.leave(tree)
        file.deleteRecursively()
        File(device, "elsewhere").renameTo(file)
        unread.of(tree, UploadingFolder.ROOT)
        assertFalse(file.exists())
    }

    @Test
    fun aFolderLeftWhileTheListCouldNotBeReadStaysForgotten() {
        for (comesBack in listOf(false, true)) {
            cloud()
            val other = "content://other/tree/1"
            for (folder in listOf(tree, other)) saved().add(Leftovers.Entry(folder, "parent", "account/1", "old.nns"))
            val file = File(device, "leftovers.json")
            val aside = File(device, "aside")
            file.renameTo(aside)
            File(file, "in the way").mkdirs()
            val leftovers = saved()
            leftovers.leave(tree)
            if (comesBack) {
                leftovers.use(tree)
                leftovers.add(Leftovers.Entry(tree, "parent", "account/2", "new.nns"))
            }
            file.deleteRecursively()
            aside.renameTo(file)
            val expected = if (comesBack) listOf("new.nns") else emptyList()
            assertEquals(expected, leftovers.of(tree, "parent").map { it.name })
            assertEquals(expected, saved().of(tree, "parent").map { it.name })
            assertEquals(listOf("old.nns"), saved().of(other, "parent").map { it.name })
        }
    }

    @Test
    fun whatIsAddedToAFullListAfterAFailedReadStays() {
        cloud()
        val file = File(device, "leftovers.json")
        val aside = File(device, "aside")
        for (n in 1..Leftovers.MOST) saved().add(Leftovers.Entry(tree, "parent", "account/$n", "file-$n"))
        file.renameTo(aside)
        File(file, "in the way").mkdirs()
        val leftovers = saved()
        leftovers.add(Leftovers.Entry(tree, "parent", "account/new", "new.nns"))
        file.deleteRecursively()
        aside.renameTo(file)
        leftovers.of(tree, "parent")
        val names = saved().of(tree, "parent").map { it.name }
        assertEquals((2..Leftovers.MOST).map { "file-$it" } + "new.nns", names)
    }

    @Test
    fun aFolderThatNeverAnswersHoldsOnlyAFewWorkers() {
        val cloud = cloud()
        val answers = CountDownLatch(1)
        val asked = AtomicInteger()
        cloud.removing = {
            asked.incrementAndGet()
            while (answers.count > 0) runCatching { answers.await() }
        }
        cloud.failsToWrite = true
        val folder = folder(timeoutMs = 500)
        for (n in 1..7) assertThrows(SyncFolderException.Unavailable::class.java) { folder.write("file-$n", sealed) }
        assertEquals(4, asked.get())
        assertEquals((1..7).map { "file-$it" }, saved().of(tree, UploadingFolder.ROOT).map { it.name })
        answers.countDown()
        awaitWorkers()
        cloud.removing = {}
        clock += Leftovers.REMOVE_AGAIN_MS
        folder.list("")
        assertTrue(cloud.server.isEmpty())
    }

    @Test
    fun aStoppedCreateKeepsWhatWasSavedBefore() {
        val cloud = cloud()
        saved().add(Leftovers.Entry(tree, "account/2", "account/50", "earlier.nns"))
        refuses(cloud, 1)
        stopWhileCreating(cloud, folder())
        assertEquals(listOf("earlier.nns"), saved().of(tree, "account/2").map { it.name })
        assertEquals(listOf("scope.nns"), saved().of(tree, UploadingFolder.ROOT).map { it.name })
    }

    @Test
    fun aFolderThatKeepsRefusingIsAskedOnceAMinute() {
        val cloud = cloud()
        val folder = folder()
        refuses(cloud, 100)
        failHalfway(cloud, folder)
        repeat(5) { folder.list("") }
        assertEquals(2, tries)
        clock += Leftovers.REMOVE_AGAIN_MS
        repeat(5) { folder.list("") }
        assertEquals(3, tries)
        clock -= 7 * 24 * 60 * 60_000L
        folder.list("")
        assertEquals(4, tries)
    }

    @Test
    fun connectingAgainDoesNotShortenTheWait() {
        val cloud = cloud()
        val leftovers = saved()
        refuses(cloud, 100)
        failHalfway(cloud, folder(leftovers))
        repeat(5) { folder(leftovers).list("") }
        assertEquals(2, tries)
    }

    @Test
    fun aSlowFolderIsCleanedUpInParts() {
        val cloud = cloud()
        val leftovers = saved()
        for (n in 1..6) leftovers.add(Leftovers.Entry(tree, UploadingFolder.ROOT, cloud.create("file-$n"), "file-$n"))
        cloud.removing = { clock += 4_000 }
        for (left in listOf(4, 2, 0)) {
            val began = clock
            assertTrue(folder(leftovers).list("").isEmpty())
            assertEquals(left, cloud.server.size)
            assertTrue(clock - began <= 8_000)
            clock += Leftovers.REMOVE_AGAIN_MS
        }
    }

    @Test
    fun aFolderThatSyncLeftIsNotRememberedAnyMore() {
        for (comesBack in listOf(false, true)) {
            val cloud = cloud()
            val leftovers = saved()
            val folder = folder(leftovers)
            refuses(cloud, 1)
            cloud.creating = {
                folder.cancelAll()
                leftovers.leave(tree)
                if (comesBack) folder(leftovers)
            }
            assertThrows(SyncFolderException.TimedOut::class.java) { folder.write("scope.nns", sealed) }
            awaitWorkers()
            assertEquals(if (comesBack) listOf("scope.nns") else emptyList(), saved().of(tree, UploadingFolder.ROOT).map { it.name })
        }
    }

    @Test
    fun aFileThatOnlySharesTheIdOrTheNameIsKept() {
        for (sameId in listOf(true, false)) {
            val cloud = cloud()
            refuses(cloud, 1)
            failHalfway(cloud, folder())
            val id = cloud.names.entries.first { it.value == "scope.nns" }.key
            if (sameId) {
                cloud.rename(id, "letter.txt")
            } else {
                cloud.delete(id)
                cloud.create("scope.nns")
            }
            val name = if (sameId) "letter.txt" else "scope.nns"
            repeat(3) {
                clock += Leftovers.REMOVE_AGAIN_MS
                assertEquals(listOf(name), folder().list("").map { it.name })
            }
            assertEquals(setOf(name), cloud.server.keys)
            assertEquals(1, tries)
        }
    }

    @Test
    fun theNameOfAnUnfinishedFileIsNotUsedAgainWhileItIsThere() {
        val cloud = cloud()
        val folder = folder()
        refuses(cloud, 2)
        failHalfway(cloud, folder)
        assertThrows(SyncFolderException.Exists::class.java) { folder.write("scope.nns", sealed) }
        folder.write("next.nns", sealed)
        cloud.finish()
        clock += Leftovers.REMOVE_AGAIN_MS
        folder.list("")
        folder.write("scope.nns", sealed)
        cloud.finish()
        repeat(3) {
            clock += Leftovers.REMOVE_AGAIN_MS
            assertEquals(listOf("next.nns", "scope.nns"), folder().list("").map { it.name }.sorted())
        }
        for (bytes in cloud.server.values) assertArrayEquals(sealed, bytes)
    }

    @Test
    fun aFileThatWasHandedOverIsNeverRemovedLater() {
        val cloud = cloud()
        val folder = folder()
        refuses(cloud, 0)
        cloud.reading = { throw FileNotFoundException("offline") }
        assertThrows(SyncFolderException.Unavailable::class.java) { folder.write("scope.nns", sealed) }
        cloud.finish()
        repeat(3) {
            clock += Leftovers.REMOVE_AGAIN_MS
            assertEquals(listOf("scope.nns"), folder().list("").map { it.name })
        }
        assertEquals(0, tries)
        assertArrayEquals(sealed, cloud.server["scope.nns"])
    }

    @Test
    fun leavingAFolderForgetsOnlyItsFiles() {
        cloud()
        val leftovers = saved()
        for (folder in listOf(tree, "content://other/tree/1")) for (n in 1..3) leftovers.add(Leftovers.Entry(folder, "parent/$n", "account/$n", "file-$n"))
        saved().leave(tree)
        for (n in 1..3) {
            assertTrue(saved().of(tree, "parent/$n").isEmpty())
            assertEquals(1, saved().of("content://other/tree/1", "parent/$n").size)
        }
        saved().leave("content://other/tree/1")
        assertFalse(File(device, "leftovers.json").exists())
    }

    @Test
    fun theSavedListStaysShortAndADamagedOneIsIgnored() {
        device.listFiles()?.forEach { it.deleteRecursively() }
        val leftovers = saved()
        for (n in 1..100) leftovers.add(Leftovers.Entry(tree, UploadingFolder.ROOT, "account/$n", "file-$n"))
        assertEquals((37..100).map { "file-$it" }, saved().of(tree, UploadingFolder.ROOT).map { it.name })
        File(device, "leftovers.json").writeText("{\"files\":[{\"tree\":1")
        assertTrue(saved().of(tree, UploadingFolder.ROOT).isEmpty())
    }

    companion object {
        const val NEXTCLOUD = "org.nextcloud.documents"
    }
}
