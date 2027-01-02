package com.ardia.phone

import android.content.Context
import com.ardia.browser.SiteOrigin
import com.ardia.browser.SitePermission
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.jsonArray
import kotlinx.serialization.json.jsonPrimitive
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
class SitePermissionStoreTest {
    private val preferences = RuntimeEnvironment.getApplication().getSharedPreferences("site-permissions-test", Context.MODE_PRIVATE).also { it.edit().clear().commit() }
    private var clock = 1_000L

    private fun store(held: (SitePermission) -> Boolean = { true }) = SitePermissionStore(preferences, held) { clock }

    @Test
    fun anAnswerIsKeptAcrossLaunchesUnderTheSitesOrigin() {
        store().remember("https://Meet.Google.com:443/", "meet.google.com", SitePermission.Camera)
        val again = store()
        assertEquals(listOf(SiteGrant("https://meet.google.com", "meet.google.com", setOf(SiteCapability.Camera), 1_000L)), again.grants)
        assertTrue(again.allows("https://meet.google.com/", SitePermission.Camera))
        assertFalse("another port is another site", again.allows("https://meet.google.com:8443", SitePermission.Camera))
        assertFalse("http is another site", again.allows("http://meet.google.com", SitePermission.Camera))
    }

    @Test
    fun cameraAndMicrophoneTogetherIsTwoPermissionsAndEachAloneIsAllowedAfter() {
        val sites = store()
        sites.remember("https://meet.google.com", "meet.google.com", SitePermission.CameraAndMicrophone)
        assertTrue(sites.allows("https://meet.google.com", SitePermission.Camera))
        assertTrue(sites.allows("https://meet.google.com", SitePermission.Microphone))
        assertTrue(sites.allows("https://meet.google.com", SitePermission.CameraAndMicrophone))
        assertFalse(sites.allows("https://meet.google.com", SitePermission.Location))
    }

    @Test
    fun aSecondAnswerJoinsTheFirstAndMovesItsTime() {
        val sites = store()
        sites.remember("https://maps.example", "maps.example", SitePermission.Microphone)
        clock = 2_000L
        sites.remember("https://maps.example", "maps.example", SitePermission.Location)
        assertEquals(setOf(SiteCapability.Microphone, SiteCapability.Location), sites.grants.single().permissions)
        assertEquals(2_000L, sites.grants.single().grantedAt)
    }

    @Test
    fun withoutAndroidsOwnPermissionAKeptAnswerAsksAgain() {
        var cameraHeld = false
        val sites = store { permission -> permission != SitePermission.Camera || cameraHeld }
        sites.remember("https://meet.google.com", "meet.google.com", SitePermission.Camera)
        assertFalse(sites.allows("https://meet.google.com", SitePermission.Camera))
        cameraHeld = true
        assertTrue(sites.allows("https://meet.google.com", SitePermission.Camera))
    }

    @Test
    fun revokingOnePermissionKeepsTheOthersAndTheLastRemovesTheSite() {
        val sites = store()
        sites.remember("https://meet.google.com", "meet.google.com", SitePermission.CameraAndMicrophone)
        assertEquals(setOf(SiteCapability.Camera), sites.revoke("https://meet.google.com", SiteCapability.Camera))
        assertFalse(sites.allows("https://meet.google.com", SitePermission.Camera))
        assertTrue(sites.allows("https://meet.google.com", SitePermission.Microphone))
        assertEquals("a permission the site doesn't hold is refused", emptySet<SiteCapability>(), sites.revoke("https://meet.google.com", SiteCapability.Location))
        assertEquals(setOf(SiteCapability.Microphone), sites.revoke("https://meet.google.com", SiteCapability.Microphone))
        assertTrue(sites.grants.isEmpty())
        assertTrue("and it stays gone after a relaunch", store().grants.isEmpty())
    }

    @Test
    fun revokingEverythingForASiteLeavesOtherSitesAlone() {
        val sites = store()
        sites.remember("https://a.example", "a.example", SitePermission.Location)
        sites.remember("https://b.example", "b.example", SitePermission.CameraAndMicrophone)
        assertEquals(setOf(SiteCapability.Camera, SiteCapability.Microphone), sites.revoke("https://b.example", null))
        assertEquals(listOf("https://a.example"), sites.grants.map { it.origin })
        assertEquals(emptySet<SiteCapability>(), sites.revoke("https://nowhere.example", null))
    }

    @Test
    fun theListIsInHostOrderAsIPhonesIs() {
        val sites = store()
        for (host in listOf("zoom.us", "a.example", "meet.google.com")) sites.remember("https://$host", host, SitePermission.Microphone)
        assertEquals(listOf("a.example", "meet.google.com", "zoom.us"), sites.grants.map { it.host })
    }

    @Test
    fun pastTheLimitTheOldestOtherSiteGoes() {
        val sites = store()
        for (index in 0 until SitePermissionStore.LIMIT) {
            clock = 10_000L + index
            sites.remember("https://site$index.example", "site$index.example", SitePermission.Location)
        }
        clock = 99_000L
        sites.remember("https://newest.example", "newest.example", SitePermission.Location)
        assertEquals(SitePermissionStore.LIMIT, sites.grants.size)
        assertFalse(sites.grants.any { it.origin == "https://site0.example" })
        assertTrue(sites.grants.any { it.origin == "https://newest.example" })
    }

    @Test
    fun aDamagedStoreStartsEmptyRatherThanFailing() {
        preferences.edit().putString(SitePermissionStore.KEY, "{not json").commit()
        assertTrue(store().grants.isEmpty())
        preferences.edit().putString(SitePermissionStore.KEY, """[{"origin":"https://a.example","host":"a.example","permissions":["teleport"],"grantedAt":1}]""").commit()
        assertTrue("a site with no known permission is dropped", store().grants.isEmpty())
    }

    @Test
    fun originsAreTheSchemeHostAndAnyPortThatIsntTheDefault() {
        assertEquals("https://example.com", SiteOrigin.of("https://EXAMPLE.com/path?q=1"))
        assertEquals("http://localhost:8765", SiteOrigin.of("http://localhost:8765/"))
        assertEquals("http://example.com", SiteOrigin.of("http://example.com:80"))
        assertNull(SiteOrigin.of("about:blank"))
        assertNull(SiteOrigin.of("not a url"))
        assertTrue(SiteOrigin.overlaps(SitePermission.CameraAndMicrophone, setOf(SitePermission.Microphone)))
        assertFalse(SiteOrigin.overlaps(SitePermission.Camera, setOf(SitePermission.Microphone, SitePermission.Location)))
    }

    private fun grant(host: String, permissions: String = "\"camera\"", at: Int = 1) =
        """{"origin":"https://$host","host":"$host","permissions":[$permissions],"grantedAt":$at}"""

    private fun seeded(entries: List<String>): SitePermissionStore {
        preferences.edit().putString(SitePermissionStore.KEY, entries.joinToString(",", "[", "]")).commit()
        return store()
    }

    private fun storedText() = preferences.getString(SitePermissionStore.KEY, null)

    private fun stored() = Json.parseToJsonElement(checkNotNull(storedText())).jsonArray

    @Test
    fun anUnreadablePermissionHidesOnlyItselfAndKeepsItsPlaceThroughEveryEdit() {
        val future = """{"origin":"https://future.example","ratio":0.10,"big":1e999,"permissions":["telepathy"]}"""
        val noOrigin = """{"origin":"","host":"a.example","permissions":["camera"],"grantedAt":1}"""
        val numberOrigin = """{"origin":42,"host":"a.example","permissions":["camera"],"grantedAt":1}"""
        val otherShape = """{"origin":"https://b.example","host":"b.example","permissions":[{"kind":"camera"}],"grantedAt":1}"""
        val sites = seeded(listOf(future, grant("z.example"), noOrigin, "7", grant("a.example"), numberOrigin, otherShape))
        assertEquals(listOf("a.example", "z.example"), sites.grants.map { it.host })
        assertTrue(sites.allows("https://z.example", SitePermission.Camera))
        sites.remember("https://z.example", "z.example", SitePermission.Location)
        sites.remember("https://new.example", "new.example", SitePermission.Camera)
        assertEquals(
            listOf("https://future.example", "https://z.example", "", "7", "https://a.example", "42", "https://b.example", "https://new.example"),
            stored().map { (it as? JsonObject)?.get("origin")?.jsonPrimitive?.content ?: "$it" },
        )
        assertEquals(sites.grants, store().grants)
        for (host in listOf("z.example", "a.example", "new.example")) sites.revoke("https://$host", null)
        assertTrue(sites.grants.isEmpty())
        assertEquals("[$future,$noOrigin,7,$numberOrigin,$otherShape]", storedText())
    }

    @Test
    fun aPermissionThisVersionDoesNotKnowStaysWithItsSiteUntilTheSiteIsRevoked() {
        val sites = seeded(listOf(grant("a.example", "\"telepathy\""), grant("b.example", "\"camera\",\"telepathy\",\"location\"")))
        sites.remember("https://a.example", "a.example", SitePermission.Camera)
        sites.revoke("https://b.example", SiteCapability.Camera)
        assertEquals(
            listOf("""["camera","telepathy"]""", """["location","telepathy"]"""),
            stored().map { (it as JsonObject)["permissions"].toString() },
        )
        sites.revoke("https://a.example", SiteCapability.Camera)
        sites.revoke("https://b.example", null)
        assertEquals("[]", storedText())
        val other = grant("other.example", "\"telepathy\"")
        val split = seeded(listOf(grant("a.example", "\"telepathy\""), other, grant("a.example", "\"camera\",\"location\"")))
        split.revoke("https://a.example", SiteCapability.Camera)
        assertEquals(3, stored().size)
        split.revoke("https://a.example", SiteCapability.Location)
        assertEquals("[$other]", storedText())
    }

    @Test
    fun permissionsPastTheLimitStayUsableAndCanBeRevoked() {
        val count = SitePermissionStore.LIMIT + 2
        val sites = seeded(List(count) { grant("s$it.example", at = it) } + grant("s1.example", "\"location\""))
        assertEquals(count, sites.grants.size)
        assertFalse(sites.allows("https://s1.example", SitePermission.Location))
        assertEquals(setOf(SiteCapability.Camera), sites.revoke("https://s${count - 1}.example", null))
        assertEquals(count - 1, stored().size)
        sites.remember("https://new.example", "new.example", SitePermission.Camera)
        assertEquals(count - 1, sites.grants.size)
        assertFalse(sites.grants.any { it.host == "s0.example" })
        assertEquals(sites.grants, store().grants)
    }

    @Test
    fun textThatIsNotAListIsKeptWhenAPermissionIsGiven() {
        for (raw in listOf("nope", "{broken", """{"origin":"https://a.example"}""", "\"text\"")) {
            preferences.edit().putString(SitePermissionStore.KEY, raw).commit()
            val sites = store()
            assertTrue(sites.grants.isEmpty())
            sites.remember("https://a.example", "a.example", SitePermission.Camera)
            assertEquals(raw, stored().first().jsonPrimitive.content)
            assertEquals(listOf("https://a.example"), store().grants.map { it.origin })
        }
    }
}
