package com.ardia.sync

import com.ardia.sync.core.Base32
import com.ardia.sync.core.FileKeyStore
import com.ardia.sync.core.RecoveryPhrase
import com.ardia.sync.core.SyncKeyRecord
import com.ardia.sync.core.SyncKeys
import com.ardia.sync.core.SyncStorage
import java.io.File
import java.nio.file.Files
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class RelayKeySeparationTest {
    private val sync = Files.createTempDirectory("relay-keys").toFile()
    private val keyFolder = File(sync, "Keys")
    private val keys = FileKeyStore(keyFolder)
    private val entropy = ByteArray(RecoveryPhrase.ENTROPY_BYTES) { (it * 5 + 3).toByte() }
    private val root = SyncKeys.relaySyncRoot(entropy)
    private val folder = Files.createTempDirectory("relay-folder").toFile().also { dir ->
        val tag = SyncKeys(entropy).chainTag
        assertTrue(Base32.isTag(tag))
        File(dir, tag).mkdirs()
    }
    private val relay = SyncFolderLocation.Relay()
    private val engines = RecordingEngines()

    @After
    fun remove() {
        listOf(sync, folder).forEach { it.deleteRecursively() }
    }

    private class RecordingEngines : SyncEngines {
        val fake = FakeEngines()
        val material = ArrayList<ByteArray>()

        override fun open(directory: File, deviceId: String, entropy: ByteArray, storage: SyncStorage, chainSeen: Boolean, now: () -> Long, folderIdentity: String?): RunningSync {
            material += entropy.copyOf()
            return fake.open(directory, deviceId, entropy, storage, chainSeen, now, folderIdentity)
        }
    }

    private fun enabled(location: SyncFolderLocation, secret: ByteArray, seed: ByteArray? = ByteArray(32) { 4 }): String {
        val id = SyncKeys.newFileId()
        assertTrue(keys.save(secret, id))
        if (seed != null) assertTrue(keys.save(seed, "relay-ed25519:$id"))
        SyncFiles(sync).saveMeta(SyncMeta(deviceId = id, folder = location, enabled = true, chainSeen = true))
        return id
    }

    private fun service() = SyncService(sync, keys, RuntimeEnvironment.getApplication().assets, LocalFolderAccess(), engines = engines)

    @Test
    fun aRelayDeviceRunsOnTheStoredRootAlone() {
        enabled(relay, SyncKeyRecord.encodeRelayRoot(root))
        val service = service()
        service.start()
        assertTrue(service.isRunning)
        assertEquals(1, engines.material.size)
        assertArrayEquals(root, engines.material.single())
    }

    @Test
    fun legacyRelayKeysAskForAFreshPairing() {
        for (legacy in listOf(entropy, "CDK1".toByteArray() + root, "CDK1".toByteArray() + entropy)) {
            remove()
            sync.mkdirs()
            val id = enabled(relay, legacy)
            val service = service()
            service.start()
            assertFalse(service.isRunning)
            assertFalse(service.isEnabled)
            assertEquals(SyncPhase.Reset, service.phase)
            assertEquals(SyncStatusText.RELAY_RESET_MESSAGE, service.statusText)
            assertTrue(SyncFiles(sync).loadMeta().outOfSync)
            service.acknowledgeReset()
            assertNull(keys.load(id))
            assertNull(keys.load("relay-ed25519:$id"))
        }
        assertTrue(engines.material.isEmpty())
    }

    @Test
    fun aRootIsNeverUsedForAFolder() {
        enabled(SyncFolderLocation.Path(folder.path, folder.name), SyncKeyRecord.encodeRelayRoot(root), seed = null)
        val service = service()
        service.start()
        assertFalse(service.isRunning)
        assertEquals(SyncPhase.Reset, service.phase)
        assertEquals(SyncStatusText.RESET_MESSAGE, service.statusText)
        assertTrue(engines.material.isEmpty())
    }

    @Test
    fun aFolderDeviceKeepsItsFormat() {
        enabled(SyncFolderLocation.Path(folder.path, folder.name), entropy.copyOf(), seed = null)
        val service = service()
        service.start()
        assertTrue(service.isRunning)
        assertArrayEquals(entropy, engines.material.single())
    }

    @Test
    fun aRelayDeviceWithoutItsSigningSeedAsksForItsRecoveryKit() {
        val id = enabled(relay, SyncKeyRecord.encodeRelayRoot(root), seed = null)
        val service = service()
        service.start()
        assertFalse(service.isRunning)
        assertEquals(SyncPhase.Locked, service.phase)
        assertArrayEquals(SyncKeyRecord.encodeRelayRoot(root), keys.load(id))
        assertNull(keys.load("relay-ed25519:$id"))
        assertTrue(engines.material.isEmpty())
    }

    @Test
    fun changingBetweenAFolderAndTheRelayIsRefused() {
        val folderId = enabled(SyncFolderLocation.Path(folder.path, folder.name), entropy.copyOf(), seed = null)
        val folderService = service()
        folderService.start()
        assertEquals(ConnectResult.Mismatch, folderService.changeFolder(SyncFolderPick.Relay()))
        assertNull(keys.load("relay-ed25519:$folderId"))
        assertArrayEquals(entropy, keys.load(folderId))
        folderService.close()

        remove()
        sync.mkdirs()
        folder.mkdirs()
        File(folder, SyncKeys(entropy).chainTag).mkdirs()
        val relayId = enabled(relay, SyncKeyRecord.encodeRelayRoot(root))
        val relayService = service()
        relayService.start()
        assertEquals(ConnectResult.Mismatch, relayService.changeFolder(SyncFolderPick.Folder(folder)))
        assertEquals(relay, SyncFiles(sync).loadMeta().folder)
        assertArrayEquals(SyncKeyRecord.encodeRelayRoot(root), keys.load(relayId))
        relayService.close()
    }
}
