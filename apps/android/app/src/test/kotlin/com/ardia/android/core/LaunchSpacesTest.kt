package com.ardia.android.core

import com.ardia.android.media.shownTabs
import com.ardia.android.testing.MemorySharedPreferences
import com.ardia.mobile.Core
import com.ardia.mobile.CoreConfig
import com.ardia.mobile.OpenRequest
import com.ardia.mobile.TabAction
import com.ardia.mobile.TabOrigin
import com.ardia.mobile.TabSpaces
import com.ardia.mobile.Tabs
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.runBlocking
import org.junit.Assert.assertEquals
import org.junit.Rule
import org.junit.Test
import org.junit.rules.TemporaryFolder
import java.io.File

class LaunchSpacesTest {
    @get:Rule
    val folder = TemporaryFolder()

    private val known = listOf("home", "work")
    private val launchSpaces = LaunchSpaces(MemorySharedPreferences())

    private fun launched(test: (CoreStore) -> Unit) = runBlocking {
        val core = Core.open(
            CoreConfig(
                dataDir = File(folder.root, "core").absolutePath,
                appGroupDir = File(folder.root, "group").apply { mkdirs() }.absolutePath,
                legacyExpoDb = null,
                workerThreads = 2u,
                checkIntegrity = true,
            ),
        )
        val scope = CoroutineScope(SupervisorJob())
        launchSpaces.restore(core.tabs())
        test(CoreStore(core, scope, ExpoUpgradeReport(ExpoDatabase.NoExpoData, 0, 0), launchSpaces = launchSpaces))
        scope.cancel()
        core.shutdown()
    }

    private fun Tabs.open(spaceId: String?, at: Long, isPrivate: Boolean = false) {
        apply(TabAction.Open(OpenRequest("https://example.org/$at", null, TabOrigin.TYPED, isPrivate, null, true, spaceId, null, null)), at)
    }

    private fun CoreStore.assertCounts(regular: Int, private: Int = 0) {
        for ((side, count) in listOf(false to regular, true to private)) {
            val shown = snapshot.value.shownTabs(side).map { it.id }
            assertEquals(tabs.deckOrder().filter { it.isPrivate == side }.map { it.id }, shown)
            assertEquals(count, shown.size)
        }
    }

    @Test
    fun theCountIsTheCurrentSpacesFromTheFirstSnapshotOfEveryLaunch() {
        launched { store ->
            listOf("work", "work", null, "home", "gone").forEachIndexed { at, space -> store.tabs.open(space, at + 1L) }
            store.tabs.open(null, 6L, isPrivate = true)
            store.refreshTabs()
            store.assertCounts(regular = 5, private = 1)
            store.tabs.apply(TabAction.CloseAllPrivate, 7L)
            store.showSpaces(known, "home")
            store.assertCounts(regular = 3)
        }
        launched { store ->
            store.assertCounts(regular = 3)
            store.tabs.setSpaces(TabSpaces("work", "home", known))
            store.showSpaces(known, "home")
            store.assertCounts(regular = 2)
        }
        launched { store ->
            store.assertCounts(regular = 2)
            store.showSpaces(emptyList(), null)
            store.assertCounts(regular = 5)
        }
        launched { store -> store.assertCounts(regular = 5) }
    }
}
