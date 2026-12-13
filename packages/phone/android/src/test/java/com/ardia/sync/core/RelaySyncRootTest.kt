package com.ardia.sync.core

import com.ardia.sync.RelayPairingJoin
import org.junit.Assert.assertArrayEquals
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertNotEquals
import org.junit.Assert.assertNull
import org.junit.Assert.assertThrows
import org.junit.Test

class RelaySyncRootTest {
    private val counting = ByteArray(32) { it.toByte() }

    @Test
    fun theRelaySyncRootMatchesItsKnownVectors() {
        assertEquals("3d0b8908f9347fc11e5d1cef150b3758ecfcfb9237fecee40f1f1369489bc4d9", hex(SyncKeys.relaySyncRoot(counting)))
        assertEquals("249cdb80e34d4f71dd8438ab56272fca929bafafca1a79247ad5176dfa23d68d", hex(SyncKeys.relaySyncRoot(ByteArray(32))))
        assertEquals("36647e53d5e747967da5c42a2f8a78224ed22b49317d9a98709c2fd6a2536596", hex(SyncKeys.deriveRecoverySeed(counting)))
    }

    @Test
    fun relayDataComesFromTheRootAndRecoveryOnlyFromThePhrase() {
        val root = SyncKeys.relaySyncRoot(counting)
        val relay = SyncKeys(root)
        val folder = SyncKeys(counting)
        assertNotEquals(folder.chainTag, relay.chainTag)
        assertFalse(root.contentEquals(counting))
        assertFalse(SyncKeys.deriveRecoverySeed(counting).contentEquals(root))
        val sealed = relay.seal("tab".toByteArray(), "scope", "file")
        assertArrayEquals("tab".toByteArray(), SyncKeys(root.copyOf()).open(sealed, "scope", "file"))
        assertThrows(SyncKeys.Failure.Authentication::class.java) { folder.open(sealed, "scope", "file") }
        assertThrows(IllegalArgumentException::class.java) { SyncKeys.relaySyncRoot(ByteArray(16)) }
        assertThrows(IllegalArgumentException::class.java) { SyncKeys.deriveRecoverySeed(ByteArray(36)) }
    }

    @Test
    fun aRelayRecordHoldsOnlyTheMarkedRoot() {
        val root = SyncKeys.relaySyncRoot(counting)
        val record = SyncKeyRecord.encodeRelayRoot(root)
        assertEquals(36, record.size)
        assertArrayEquals("CDK2".toByteArray(), record.copyOf(4))
        assertArrayEquals(root, SyncKeyRecord.keyMaterial(record, relay = true))
        assertFalse(record.copyOfRange(4, 36).contentEquals(counting))
    }

    @Test
    fun legacyAndCrossModeRecordsAreRefused() {
        val root = SyncKeys.relaySyncRoot(counting)
        val cdk2 = SyncKeyRecord.encodeRelayRoot(root)
        val cdk1 = "CDK1".toByteArray() + root
        assertNull(SyncKeyRecord.keyMaterial(counting, relay = true))
        assertNull(SyncKeyRecord.keyMaterial(cdk1, relay = true))
        assertNull(SyncKeyRecord.keyMaterial(cdk2, relay = false))
        assertNull(SyncKeyRecord.keyMaterial(cdk1, relay = false))
        assertNull(SyncKeyRecord.keyMaterial(cdk2.copyOf(35), relay = true))
        assertArrayEquals(counting, SyncKeyRecord.keyMaterial(counting, relay = false))
        assertArrayEquals(counting, SyncKeyRecord.encode(counting, relay = false))
        assertArrayEquals(cdk2, SyncKeyRecord.encode(root, relay = true))
        assertThrows(IllegalArgumentException::class.java) { SyncKeyRecord.encodeRelayRoot(ByteArray(16)) }
    }

    @Test
    fun pairingUsesTheV2Info() {
        assertEquals("ardia-sync-pair-cdk/v2", RelayPairingJoin.PAIRING_INFO)
    }

    private fun hex(bytes: ByteArray): String = bytes.joinToString("") { "%02x".format(it) }
}
