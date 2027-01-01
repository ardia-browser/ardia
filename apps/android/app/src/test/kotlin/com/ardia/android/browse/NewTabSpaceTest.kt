package com.ardia.android.browse

import com.ardia.android.media.shownTabs
import com.ardia.mobile.Core
import com.ardia.mobile.CoreConfig
import com.ardia.mobile.TabAction
import com.ardia.mobile.TabOrigin
import com.ardia.mobile.TabSpaces
import kotlinx.coroutines.runBlocking
import org.junit.After
import org.junit.Assert.assertEquals
import org.junit.Assert.assertNull
import org.junit.Before
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class NewTabSpaceTest {
    @get:Rule
    val folder = TemporaryFolder()

    private lateinit var core: Core
    private val tabs by lazy { core.tabs() }

    @Before
    fun openCore() {
        val config = CoreConfig(
            dataDir = File(folder.root, "core").absolutePath,
            appGroupDir = File(folder.root, "group").apply { mkdirs() }.absolutePath,
            legacyExpoDb = null,
            workerThreads = 2u,
            checkIntegrity = true,
        )
        core = runBlocking { Core.open(config) }
        view("work")
    }

    @After
    fun closeCore() = runBlocking { core.shutdown() }

    private fun view(space: String) {
        tabs.setSpaces(TabSpaces(current = space, defaultId = "personal", known = listOf("personal", "work")))
    }

    private fun open(
        isPrivate: Boolean = false,
        after: String? = tabs.snapshot().selectedId,
        spaceId: String? = null,
    ) = checkNotNull(
        tabs.apply(
            TabAction.Open(
                newTabRequest("https://example.org/", null, TabOrigin.TYPED, isPrivate, true, after, spaceId, tabs.snapshot()),
            ),
            System.currentTimeMillis(),
        ).opened,
    )

    @Test
    fun aTabOpenedInAnEmptySpaceBelongsToThatSpace() {
        val opened = open()
        assertEquals("work", opened.spaceId)
        assertEquals(opened.id, tabs.snapshot().selectedId)
    }

    @Test
    fun anExplicitSpaceWinsOverTheViewedOne() {
        assertEquals("personal", open(spaceId = "personal").spaceId)
    }

    @Test
    fun aPrivateTabHasNoSpace() {
        assertNull(open(isPrivate = true, spaceId = "personal").spaceId)
    }

    @Test
    fun aPrivateOrClosedOpenerLeavesTheViewedSpace() {
        val private = open(isPrivate = true).id
        assertEquals("work", open(after = private).spaceId)
        val closed = open().id
        tabs.apply(TabAction.Close(closed), System.currentTimeMillis())
        assertEquals("work", open(after = closed).spaceId)
    }

    @Test
    fun aRegularOpenerKeepsItsSpace() {
        val opener = open(spaceId = "personal").id
        assertEquals("personal", open(after = opener).spaceId)
    }

    @Test
    fun aNewTabIsAlwaysAmongTheTabsShown() {
        assertEquals(listOf(open().id), tabs.deckSnapshot().order.map { it.id })
    }

    @Test
    fun theBarCountsTheTabsThatTheDeckShows() {
        fun assertCounts(vararg counts: Int) = assertEquals(
            counts.toList(),
            listOf(false, true).map { side ->
                val shown = tabs.snapshot().shownTabs(side).map { it.id }
                assertEquals(tabs.deckOrder().filter { it.isPrivate == side }.map { it.id }, shown)
                shown.size
            },
        )
        tabs.setSpaces(TabSpaces(current = null, defaultId = null, known = emptyList()))
        listOf("work", "work", null, "personal", "gone").forEach { open(after = null, spaceId = it) }
        open(isPrivate = true)
        assertCounts(5, 1)
        view("work")
        assertCounts(2, 1)
        view("personal")
        assertCounts(3, 1)
        view("deleted")
        assertCounts(5, 1)
    }

    @Test
    fun aTabHasNoSpaceUntilOneIsViewed() {
        tabs.setSpaces(TabSpaces(current = null, defaultId = null, known = emptyList()))
        assertNull(open().spaceId)
    }

    @Test
    fun aViewedSpaceThatIsNotKnownIsNotUsed() {
        view("deleted")
        assertNull(open().spaceId)
    }
}
