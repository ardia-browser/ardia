package com.ardia.phone

import android.content.Context
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class PhoneSiteZoomTest {
    private val preferences = RuntimeEnvironment.getApplication().getSharedPreferences("site-zoom-test", Context.MODE_PRIVATE)
    private val sites = PhoneSitePreferences(preferences)

    @Before
    fun clear() {
        preferences.edit().clear().commit()
    }

    @Test
    fun aSiteKeepsItsOwnZoomEvenAtOneHundredPercent() {
        assertNull(sites.pageZoom("example.com", false))
        sites.setPageZoom("www.Example.com", false, 1.0)
        assertEquals(1.0, PhoneSitePreferences(preferences).pageZoom("example.com", false)!!, 0.0)
        sites.setPageZoom("example.com", false, null)
        assertNull(sites.pageZoom("example.com", false))
    }

    @Test
    fun privateZoomIsForgottenWithThePrivateSession() {
        sites.setPageZoom("example.com", false, 1.5)
        sites.setPageZoom("example.com", true, null)
        assertNull(sites.pageZoom("example.com", true))
        assertEquals(1.5, sites.pageZoom("example.com", false)!!, 0.0)
        sites.endPrivateBrowsing()
        assertEquals(1.5, sites.pageZoom("example.com", true)!!, 0.0)
    }

    @Test
    fun damagedOrOutOfRangeZoomsNeverReachThePage() {
        preferences.edit().putString("pageZoom.sites", """{"text.test":"wide","huge.test":90,"tiny.test":-4}""").commit()
        assertNull(sites.pageZoom("text.test", false))
        assertEquals(3.0, sites.pageZoom("huge.test", false)!!, 0.0)
        assertEquals(0.5, sites.pageZoom("tiny.test", false)!!, 0.0)
    }
}
