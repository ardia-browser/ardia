package com.ardia.android

import android.view.View
import android.widget.Toast
import com.ardia.browser.BrowserUrl
import com.ardia.browser.FindResult
import com.ardia.browser.FullscreenVideo
import com.ardia.browser.Page
import com.ardia.browser.PageDownload
import com.ardia.browser.PageEvent
import com.ardia.browser.PageRequest
import com.ardia.browser.PageSecurity
import com.ardia.browser.PageSetup
import com.ardia.browser.PageState
import com.ardia.browser.ReadableContentException
import com.ardia.browser.VisitKind
import kotlinx.coroutines.flow.MutableSharedFlow
import kotlinx.coroutines.flow.MutableStateFlow
import org.chromium.content_public.browser.LoadUrlParams
import org.chromium.content_public.browser.NavigationHandle
import org.chromium.content_public.browser.Visibility
import org.chromium.content_public.browser.WebContentsObserver
import org.chromium.content_shell.Shell
import org.chromium.content_shell.ShellManager
import org.chromium.url.GURL

internal class ChromiumPage(
    override val id: String,
    setup: PageSetup,
    private val remove: () -> Unit,
) : Page {
    override val isPrivate = false
    override val state = MutableStateFlow(PageState(url = setup.url, title = setup.title))
    override val view = MutableStateFlow<View?>(null)
    override val events = MutableSharedFlow<PageEvent>(extraBufferCapacity = 16)
    override val request = MutableStateFlow<PageRequest?>(null)
    override val fullscreen = MutableStateFlow<FullscreenVideo?>(null)
    override val find = MutableStateFlow<FindResult?>(null)
    private var shell: Shell? = null
    private var observer: WebContentsObserver? = null
    private var visit = setup.firstVisit
    private val contents get() = shell?.takeUnless { it.isDestroyed }?.webContents?.takeUnless { it.isDestroyed }
    private val navigation get() = contents?.navigationController

    fun show(manager: ShellManager) {
        val current = shell
        if (current != null && !current.isDestroyed) {
            manager.selectArdiaTab(current)
            current.webContents.updateWebContentsVisibility(Visibility.VISIBLE)
        } else {
            val tab = manager.openArdiaTab(requireNotNull(state.value.url))
            shell = tab
            val contents = tab.webContents
            state.value = state.value.nextNavigation().copy(isLive = true, isLoading = true)
            observer = object : WebContentsObserver(contents) {
                override fun didStartLoading(url: GURL) {
                    state.value = state.value.nextNavigation().copy(isLoading = true, progress = 0f)
                }

                override fun loadProgressChanged(progress: Float) {
                    state.value = state.value.copy(progress = progress)
                }

                override fun titleWasSet(title: String) {
                    state.value = state.value.copy(title = title)
                }

                override fun didFinishNavigationInPrimaryMainFrame(handle: NavigationHandle) {
                    if (!handle.hasCommitted()) return
                    val url = contents.lastCommittedUrl.spec
                    val history = contents.navigationController
                    state.value = state.value.copy(
                        url = url, title = contents.title, canGoBack = history.canGoBack(),
                        canGoForward = history.canGoForward(), visibleCommits = state.value.visibleCommits + 1,
                        security = if (BrowserUrl.scheme(url) == "http") PageSecurity.Insecure else PageSecurity.None,
                    )
                    if (BrowserUrl.isWeb(url)) {
                        events.tryEmit(PageEvent.Visited(url, contents.title, if (handle.isSameDocument) VisitKind.SameDocument else visit))
                    }
                    visit = VisitKind.Link
                }

                override fun didStopLoading(url: GURL, isKnownValid: Boolean) {
                    state.value = state.value.copy(isLoading = false, progress = 1f, loadCompletions = state.value.loadCompletions + 1)
                }

                override fun webContentsDestroyed() {
                    if (shell === tab) {
                        shell = null
                        observer = null
                        view.value = null
                        state.value = state.value.copy(isLive = false, isLoading = false)
                        events.tryEmit(PageEvent.CloseRequested)
                    }
                }
            }
        }
        view.value = manager
    }

    fun hide() {
        view.value = null
        shell?.takeUnless { it.isDestroyed }?.webContents?.updateWebContentsVisibility(Visibility.HIDDEN)
    }

    fun release() {
        observer?.observe(null)
        observer = null
        hide()
        shell?.close()
        shell = null
        state.value = state.value.copy(isLive = false, isLoading = false, canGoBack = false, canGoForward = false)
        visit = VisitKind.Restored
    }

    override fun close() = remove()

    override fun load(url: String) {
        if (!BrowserUrl.isWeb(url)) return
        visit = VisitKind.Typed
        val live = navigation
        if (live == null) state.value = state.value.copy(url = url, title = "") else live.loadUrl(LoadUrlParams(url))
    }

    override fun goBack() = history(false)

    override fun goForward() = history(true)

    private fun history(forward: Boolean): Boolean {
        val controller = navigation ?: return false
        if (forward && !controller.canGoForward() || !forward && !controller.canGoBack()) return false
        visit = VisitKind.BackForward
        if (forward) controller.goForward() else controller.goBack()
        return true
    }

    override fun reload() { navigation?.reload(true) }

    override fun stop() { contents?.stop() }

    override fun setDesktopSite(enabled: Boolean) {
        navigation?.setUseDesktopUserAgent(enabled, true, false)
        state.value = state.value.copy(isDesktopSite = enabled)
    }

    override fun download(url: String, fileName: String?) {
        if (!BrowserUrl.isWeb(url)) return
        events.tryEmit(PageEvent.Download(PageDownload(url, fileName ?: "download", null, -1, null, null, null, false)))
    }

    private fun unavailable() {
        view.value?.let { Toast.makeText(it.context, "Unavailable in the Chromium preview", Toast.LENGTH_SHORT).show() }
    }

    override fun find(text: String) = unavailable()
    override fun findNext() = unavailable()
    override fun findPrevious() = unavailable()
    override fun endFind() { find.value = null }
    override fun setPageZoom(zoom: Double) = unavailable()
    override fun zoomIn() = unavailable()
    override fun zoomOut() = unavailable()
    override suspend fun readableContent() = throw ReadableContentException(ReadableContentException.Reason.NotReadable)
    override suspend fun snapshot(maxWidth: Int, windowCopy: Boolean) = null
    override suspend fun sampleTone(topInset: Int, bottomInset: Int) = null
    override fun saveState() = null
}
