package com.ardia.android

import android.app.Activity
import android.app.Application
import android.graphics.Path
import android.view.animation.PathInterpolator
import com.ardia.browser.BundledTabs
import com.ardia.browser.Page
import com.ardia.browser.PageSetup
import org.chromium.base.CommandLine
import org.chromium.base.library_loader.LibraryLoader
import org.chromium.base.library_loader.LibraryProcessType
import org.chromium.content_public.browser.BrowserStartupController
import org.chromium.content_public.browser.DeviceUtils
import org.chromium.content_shell.ShellManager
import org.chromium.content_shell_apk.ContentShellApplication
import org.chromium.ui.base.ActivityWindowAndroid
import org.chromium.ui.base.IntentRequestTracker

class ChromiumEmphasizedInterpolator : PathInterpolator(Path().apply {
    moveTo(0f, 0f)
    cubicTo(0.05f, 0f, 0.133333f, 0.06f, 0.166666f, 0.4f)
    cubicTo(0.208333f, 0.82f, 0.25f, 1f, 1f, 1f)
})

open class EngineApplication : ContentShellApplication() {
    val engineChild get() = Application.getProcessName().contains(':')
    val bundledTabs: BundledTabs? by lazy { ChromiumTabs() }
}

private class ChromiumTabs : BundledTabs {
    override val version = BuildConfig.CHROMIUM_VERSION
    private val pages = mutableMapOf<String, ChromiumPage>()
    override val liveIds get() = pages.values.filter { it.state.value.isLive }.map { it.id }
    private var selected: String? = null
    private var activity: Activity? = null
    private var window: ActivityWindowAndroid? = null
    private var manager: ShellManager? = null

    override fun attach(activity: Activity) {
        if (this.activity === activity) return
        detach()
        this.activity = activity
        show(selected)
    }

    private fun start(host: Activity): ShellManager {
        if (!CommandLine.isInitialized()) CommandLine.init(emptyArray())
        DeviceUtils.updateDeviceSpecificUserAgentSwitch(host)
        LibraryLoader.getInstance().ensureInitialized()
        val surface = ShellManager(host, null)
        val attached = ActivityWindowAndroid(host, true, IntentRequestTracker.createFromActivity(host), null, true)
        window = attached
        surface.setWindow(attached)
        BrowserStartupController.getInstance().startBrowserProcessesSync(LibraryProcessType.PROCESS_BROWSER, false, false)
        manager = surface
        return surface
    }

    override fun detach() {
        pages.values.forEach { it.release() }
        manager?.destroy()
        manager = null
        window?.destroy()
        window = null
        activity = null
    }

    override fun existing(id: String): Page? = pages[id]

    override fun open(id: String, setup: PageSetup): Page =
        pages.getOrPut(id) { ChromiumPage(id, setup) { close(id) } }

    override fun show(id: String?) {
        if (selected != id) pages[selected]?.hide()
        selected = id
        val host = activity ?: return
        val page = pages[id] ?: return
        page.show(manager ?: start(host))
    }

    override fun close(id: String) {
        if (selected == id) selected = null
        pages.remove(id)?.release()
    }
}
