package com.ardia.android.system

import android.app.Application
import android.content.pm.ShortcutManager
import androidx.core.content.pm.ShortcutManagerCompat
import com.ardia.mobile.Space
import org.junit.Assert.assertEquals
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@Config(sdk = [34])
@RunWith(RobolectricTestRunner::class)
class SpaceShortcutsShadowTest {
    private val app: Application = RuntimeEnvironment.getApplication()
    private val manager: ShortcutManager get() = app.getSystemService(ShortcutManager::class.java)

    private fun space(id: String, name: String, isDefault: Boolean = false, icon: String? = null, color: String? = null) = Space(
        id = id,
        name = name,
        color = color,
        icon = icon,
        isDefault = isDefault,
        isCurrent = false,
        openTabs = 0u,
    )

    @Test
    fun publishRegistersDynamicShortcutsWithSignedSpaceIntents() {
        val spaces = listOf(
            space("work-1", "Work", icon = "briefcase", color = "#3366FF"),
            space("home-1", "Home", isDefault = true, icon = "🏠", color = "green"),
        )
        SpaceShortcuts(app).publish(spaces)
        val published = manager.dynamicShortcuts
        assertEquals(2, published.size)
        assertEquals(setOf("space:home-1", "space:work-1"), published.map { it.id }.toSet())
        assertEquals(setOf("Home", "Work"), published.map { it.shortLabel.toString() }.toSet())
        val intent = published.first { it.id == "space:home-1" }.intent!!
        assertEquals("android.intent.action.VIEW", intent.action)
        assertEquals("ardia://space/home-1", intent.dataString)
    }

    @Test
    fun publishWithNoSpacesClearsDynamicShortcuts() {
        SpaceShortcuts(app).publish(listOf(space("work-1", "Work")))
        assertEquals(1, manager.dynamicShortcuts.size)
        SpaceShortcuts(app).publish(emptyList())
        assertEquals(0, manager.dynamicShortcuts.size)
    }

    @Test
    fun publishRespectsTheStaticShortcutBudget() {
        val many = (0 until 20).map { space("space-$it", "Space $it") }
        SpaceShortcuts(app).publish(many)
        val published = manager.dynamicShortcuts
        val max = ShortcutManagerCompat.getMaxShortcutCountPerActivity(app)
        assertTrue("published=${published.size} max=$max", published.size <= max - 5)
        assertTrue(published.isNotEmpty())
    }

    @Test
    fun publishSkipsInvalidIds() {
        SpaceShortcuts(app).publish(listOf(space("good-1", "Good"), space("bad id!", "Bad"), space("", "Empty")))
        assertEquals(listOf("space:good-1"), manager.dynamicShortcuts.map { it.id })
    }
}
