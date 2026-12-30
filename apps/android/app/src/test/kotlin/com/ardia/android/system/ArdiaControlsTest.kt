package com.ardia.android.system

import android.app.Application
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.Shadows
import org.robolectric.annotation.Config

@Config(sdk = [34])
@RunWith(RobolectricTestRunner::class)
class ArdiaControlsTest {
    private val app: Application = RuntimeEnvironment.getApplication()

    @Test
    fun controlsPublishSearchVoiceIncognitoAndDownloads() {
        val controls = ArdiaControls.controls(app)
        assertEquals(listOf("search", "voice", "incognito", "downloads"), controls.map { it.controlId })
        assertEquals(listOf("Search", "Voice Search", "Incognito Tab", "Downloads"), controls.map { it.title.toString() })
        assertTrue(controls.all { it.structure == "Ardia" })
        val routes = controls.map { control ->
            val saved = Shadows.shadowOf(control.appIntent).savedIntent
            saved.dataString
        }
        assertEquals(
            listOf("ardia://search", "ardia://voice", "ardia://incognito", "ardia://downloads"),
            routes,
        )
    }
}
