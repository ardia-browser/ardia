package com.ardia.sync

import com.ardia.sync.core.FileKeyStore
import com.ardia.sync.core.FolderStorage
import com.ardia.sync.core.RecoveryPhrase
import com.ardia.sync.core.SyncKeyRecord
import com.ardia.sync.core.SyncKeyStore
import com.ardia.sync.core.SyncKeys
import com.ardia.sync.core.SyncStorage
import com.ardia.sync.core.SyncStorageUnavailable
import java.io.File
import java.io.IOException
import java.nio.file.Files
import java.util.Collections
import java.util.concurrent.atomic.AtomicBoolean
import java.util.concurrent.atomic.AtomicInteger
import okhttp3.mockwebserver.Dispatcher
import okhttp3.mockwebserver.MockResponse
import okhttp3.mockwebserver.MockWebServer
import okhttp3.mockwebserver.RecordedRequest
import org.json.JSONObject
import org.junit.After
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNotNull
import org.junit.Assert.assertNull
import org.junit.Assert.assertTrue
import org.junit.Assert.fail
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class RelayRecoveryTest {
    private val sync = Files.createTempDirectory("relay-recovery").toFile()
    private val files = SyncFiles(sync)
    private val keys = RefusingKeys(FileKeyStore(File(sync, "Keys")))
    private val entropy = ByteArray(RecoveryPhrase.ENTROPY_BYTES) { (it * 11 + 2).toByte() }
    private val phrase = RecoveryPhrase.words(entropy).joinToString(" ")
    private val root = SyncKeys.relaySyncRoot(entropy)
    private val chainTag = SyncKeys(root).chainTag
    private val servers = ArrayList<MockWebServer>()

    @After
    fun remove() {
        servers.forEach { runCatching { it.shutdown() } }
        sync.deleteRecursively()
    }

    private class RefusingKeys(private val inner: FileKeyStore) : SyncKeyStore {
        var refuseRoots = false

        override fun load(account: String): ByteArray? = inner.load(account)

        override fun save(secret: ByteArray, account: String): Boolean =
            if (refuseRoots && !account.startsWith(SEED_PREFIX)) false else inner.save(secret, account)

        override fun delete(account: String) = inner.delete(account)
    }

    private class FlakyEngines : SyncEngines {
        val fake = FakeEngines()
        var failures = 0
        var attempts = 0

        override fun open(directory: File, deviceId: String, entropy: ByteArray, storage: SyncStorage, chainSeen: Boolean, now: () -> Long, folderIdentity: String?): RunningSync {
            attempts++
            if (failures > 0) {
                failures--
                throw IllegalStateException("engine refused to open")
            }
            return fake.open(directory, deviceId, entropy, storage, chainSeen, now, folderIdentity)
        }
    }

    private class UnreadableEngines : SyncEngines {
        val fake = FakeEngines()
        var opened = 0

        override fun open(directory: File, deviceId: String, entropy: ByteArray, storage: SyncStorage, chainSeen: Boolean, now: () -> Long, folderIdentity: String?): RunningSync {
            opened++
            return Unreadable(fake.open(directory, deviceId, entropy, storage, chainSeen, now, folderIdentity))
        }
    }

    private class Unreadable(private val inner: RunningSync) : RunningSync by inner {
        override fun cycle(local: LocalBrowsing, retiring: Boolean): CycleOutcome = throw SyncError.StateUnreadable

        override fun stop(local: LocalBrowsing): Boolean = throw SyncError.StateUnreadable
    }

    private class EnrollingRelay(val server: MockWebServer) {
        val enrolled: MutableSet<String> = Collections.synchronizedSet(HashSet())
        val recoveries = AtomicInteger()
        val url: String get() = server.url("/").toString().trimEnd('/')
    }

    private fun enrollingRelay(): EnrollingRelay {
        val server = MockWebServer().also { servers += it }
        val relay = EnrollingRelay(server)
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val path = request.path.orEmpty()
                return when {
                    path.endsWith("/recover") && request.method == "POST" -> {
                        relay.recoveries.incrementAndGet()
                        relay.enrolled += JSONObject(request.body.readUtf8()).getString("device_id")
                        MockResponse().setBody("{}")
                    }
                    path.endsWith("/hello") -> if (request.getHeader("x-ardia-device") in relay.enrolled) {
                        MockResponse().setBody(JSONObject().put("log_epoch", 1).put("key_epoch", 1).put("scopes", JSONObject()).toString())
                    } else {
                        MockResponse().setResponseCode(401)
                    }
                    else -> MockResponse().setResponseCode(404)
                }
            }
        }
        server.start()
        return relay
    }

    private fun saveRoot(id: String) = assertTrue(keys.save(SyncKeyRecord.encodeRelayRoot(root), id))

    private fun saveSeed(id: String) = assertTrue(keys.save(ByteArray(32) { 6 }, SEED_PREFIX + id))

    private fun service(engines: SyncEngines) = SyncService(sync, keys, RuntimeEnvironment.getApplication().assets, LocalFolderAccess(), engines = engines)

    private fun runningRelayDevice(): String {
        val id = SyncKeys.newFileId()
        saveRoot(id)
        saveSeed(id)
        files.saveMeta(SyncMeta(deviceId = id, folder = SyncFolderLocation.Relay(), enabled = true, chainSeen = true))
        return id
    }

    @Test
    fun aRecoveryThatFailsAfterEnrollingReusesItsIdentityAndKeepsEarlierKeys() {
        val relay = enrollingRelay()
        val location = SyncFolderLocation.Relay(relay.url)
        val old = SyncKeys.newFileId()
        val gone = SyncKeys.newFileId()
        saveRoot(old)
        saveRoot(gone)
        files.saveMeta(SyncMeta(deviceId = old, folder = location, enabled = true, chainSeen = true, retiringDeviceId = gone))
        val engines = FlakyEngines()
        val service = service(engines)
        service.start()
        assertEquals(SyncPhase.Locked, service.phase)

        keys.refuseRoots = true
        assertEquals(ConnectResult.KeyStoreFailed, service.connect(phrase, SyncFolderPick.Relay(relay.url)))
        val pending = files.loadMeta().pendingRelay!!
        assertEquals(chainTag, pending.chainTag)
        val seed = keys.load(SEED_PREFIX + pending.deviceId)!!
        assertEquals(1, relay.recoveries.get())
        assertEquals(setOf(pending.deviceId), relay.enrolled.toSet())
        assertKept(old, gone)

        keys.refuseRoots = false
        engines.failures = 1
        val unopened = service.connect(phrase, SyncFolderPick.Relay(relay.url))
        assertNotEquals(ConnectResult.Connected, unopened)
        assertEquals(ConnectResult.FolderUnavailable, unopened)
        assertFalse(service.isRunning)
        assertEquals(pending, files.loadMeta().pendingRelay)
        assertArrayEquals(seed, keys.load(SEED_PREFIX + pending.deviceId))
        assertNull(keys.load(pending.deviceId))
        assertEquals(1, relay.recoveries.get())
        assertKept(old, gone)

        assertEquals(ConnectResult.Connected, service.connect(phrase, SyncFolderPick.Relay(relay.url)))
        service.close()
        val meta = files.loadMeta()
        assertEquals(pending.deviceId, meta.deviceId)
        assertNull(meta.pendingRelay)
        assertNull(meta.retiringDeviceId)
        assertTrue(meta.enabled)
        assertArrayEquals(seed, keys.load(SEED_PREFIX + pending.deviceId))
        assertArrayEquals(SyncKeyRecord.encodeRelayRoot(root), keys.load(pending.deviceId))
        assertEquals(1, relay.recoveries.get())
        assertEquals(setOf(pending.deviceId), relay.enrolled.toSet())
        assertNull(keys.load(old))
        assertNull(keys.load(gone))
    }

    private fun assertKept(old: String, gone: String) {
        val meta = files.loadMeta()
        assertEquals(old, meta.deviceId)
        assertEquals(gone, meta.retiringDeviceId)
        assertTrue(meta.enabled)
        assertArrayEquals(SyncKeyRecord.encodeRelayRoot(root), keys.load(old))
        assertArrayEquals(SyncKeyRecord.encodeRelayRoot(root), keys.load(gone))
    }

    @Test
    fun aPairingWhoseEngineCannotOpenIsNotConnectedAndCanBeRetried() {
        val engines = FlakyEngines()
        val service = service(engines)
        val seed = ByteArray(32) { 8 }
        val client = RelaySyncClient(baseUrl = RelaySyncClient.DEFAULT_URL, chainTag = chainTag, deviceId = SyncKeys.newFileId(), deviceSeed = seed)
        engines.failures = 1
        assertEquals(ConnectResult.FolderUnavailable, service.connectPaired(client, root.copyOf(), seed.copyOf()))
        assertFalse(service.isRunning)
        assertFalse(files.loadMeta().enabled)
        assertNull(keys.load(client.deviceId))
        assertNull(keys.load(SEED_PREFIX + client.deviceId))

        assertEquals(ConnectResult.Connected, service.connectPaired(client, root.copyOf(), seed.copyOf()))
        assertTrue(service.isRunning)
        assertEquals(client.deviceId, files.loadMeta().deviceId)
        assertEquals(2, engines.attempts)
        service.close()
    }

    @Test
    fun unreadableRelayStateAsksForTheRecoveryKitOnceAndKeepsUnsentEdits() {
        val id = runningRelayDevice()
        val engines = FakeEngines()
        engines.duringCycle = { throw SyncError.StateUnreadable }
        val service = service(engines)
        service.start()
        assertTrue(service.isRunning)
        service.localDidChange()
        service.syncNow()
        assertEquals(SyncPhase.Locked, service.phase)
        assertFalse(service.isRunning)
        assertTrue(service.hasUnsentChanges)
        assertTrue(files.loadMeta().relayNeedsRecovery)

        service.syncNow()
        service.becameActive()
        assertTrue(service.backgroundCycle())
        service.resignedActive()
        val restarted = service(engines)
        restarted.start()
        assertEquals(SyncPhase.Locked, restarted.phase)
        assertEquals(1, engines.opened.size)
        assertTrue(service.hasUnsentChanges)
        assertArrayEquals(SyncKeyRecord.encodeRelayRoot(root), keys.load(id))
        assertNotNull(keys.load(SEED_PREFIX + id))
    }

    @Test
    fun stoppingWithUnreadableRelayStateKeepsItsCredentialsToRetireLater() {
        val id = runningRelayDevice()
        val engines = UnreadableEngines()
        val journal = byteArrayOf(1, 2, 3)
        files.journalFile.writeBytes(journal)
        val service = service(engines)
        service.start()
        assertTrue(service.isRunning)
        service.stopSyncing()
        assertEquals(SyncPhase.Off, service.phase)
        assertEquals(id, files.loadMeta().retiringDeviceId)
        assertNotNull(keys.load(id))
        assertNotNull(keys.load(SEED_PREFIX + id))

        service(engines).start()
        assertEquals(2, engines.opened)
        assertEquals(id, files.loadMeta().retiringDeviceId)
        assertNotNull(keys.load(id))
        assertNotNull(keys.load(SEED_PREFIX + id))
        assertEquals(id, files.readFresh()?.device)
        assertArrayEquals(journal, files.journalFile.readBytes())

        val healthy = FakeEngines()
        service(healthy).start()
        assertTrue(healthy.opened.single().stopped)
        assertNull(files.loadMeta().retiringDeviceId)
        assertNull(keys.load(id))
        assertNull(keys.load(SEED_PREFIX + id))
    }

    @Test
    fun relayCyclesAreBoundedToFourMebibytes() {
        val client = RelaySyncClient(baseUrl = RelaySyncClient.DEFAULT_URL, chainTag = chainTag, deviceId = "phone", deviceSeed = ByteArray(32) { 3 })
        assertEquals(4 * 1024 * 1024, SyncEngine.payloadBudget(RelaySyncStorage(client)))
        assertNull(SyncEngine.payloadBudget(FolderStorage(sync)))
    }

    @Test
    fun relayServerFailuresEndTheCycleAsOfflineButMissingThingsDoNot() {
        val server = MockWebServer().also { servers += it }
        val chainMissing = AtomicBoolean(false)
        server.dispatcher = object : Dispatcher() {
            override fun dispatch(request: RecordedRequest): MockResponse {
                val path = request.path.orEmpty()
                return when {
                    path.endsWith("/hello") -> if (chainMissing.get()) MockResponse().setResponseCode(404) else MockResponse().setBody("{\"log_epoch\":1,\"key_epoch\":1,\"scopes\":{}}")
                    path.contains("/blobs/gone") -> MockResponse().setResponseCode(404)
                    else -> MockResponse().setResponseCode(503)
                }
            }
        }
        server.start()
        val client = RelaySyncClient(baseUrl = server.url("/").toString(), chainTag = chainTag, deviceId = "phone", deviceSeed = ByteArray(32) { 3 })
        val storage = RelaySyncStorage(client)

        try {
            storage.names(listOf(chainTag, "scope"))
            fail()
        } catch (expected: SyncStorageUnavailable) {
        }
        assertTrue(storage.timedOut)

        storage.resume()
        try {
            storage.read(listOf(chainTag, "scope", "slow.nns"))
            fail()
        } catch (expected: SyncStorageUnavailable) {
        }
        assertTrue(storage.timedOut)

        storage.resume()
        try {
            storage.read(listOf(chainTag, "scope", "gone.nns"))
            fail()
        } catch (expected: IOException) {
            assertFalse(expected is SyncStorageUnavailable)
        }
        assertFalse(storage.timedOut)

        chainMissing.set(true)
        assertEquals(emptyList<String>(), storage.names(emptyList()))
        assertFalse(storage.timedOut)
    }

    private companion object {
        const val SEED_PREFIX = "relay-ed25519:"
    }
}
