package com.ardia.android

import android.app.Activity
import android.content.Intent
import android.os.Bundle
import com.ardia.browser.Page
import com.ardia.mobile.SettingKey
import com.ardia.mobile.TabOrigin
import java.net.InetAddress
import java.net.ServerSocket
import kotlin.concurrent.thread
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeout
import org.chromium.content_shell.ShellManager

class ChromiumSmoke : EngineComparison() {
    override fun checkEngine(page: Page) {
        val manager = page.view.value as ShellManager
        check(!requireNotNull(manager.activeShell).webContents.isDestroyed)
    }

    override fun onStart() {
        if (measuring) return super.onStart()
        val result = runCatching {
            ServerSocket(0, 8, InetAddress.getByName("127.0.0.1")).use { http ->
                thread(isDaemon = true) {
                    while (!http.isClosed) {
                        val socket = runCatching { http.accept() }.getOrNull() ?: break
                        socket.use {
                            val request = it.getInputStream().bufferedReader().readLine().orEmpty()
                            val name = request.substringAfter("GET /").substringBefore(" ")
                            val body = "<title>$name</title><p>Ardia</p>"
                            it.getOutputStream().write(("HTTP/1.1 200 OK\r\nContent-Type: text/html\r\n" +
                                "Content-Length: ${body.length}\r\nConnection: close\r\n\r\n$body").toByteArray())
                        }
                    }
                }
                runBlocking { withTimeout(60000) { exercise("http://127.0.0.1:${http.localPort}") } }
            }
        }
        finish(if (result.isSuccess) Activity.RESULT_OK else Activity.RESULT_CANCELED, Bundle().apply {
            putString("stream", result.exceptionOrNull()?.stackTraceToString() ?: "ARDIA_CHROMIUM_TAB_PASS")
        })
    }

    private suspend fun exercise(base: String) {
        val app = targetContext.applicationContext as ArdiaRustApp
        val browser = (app.launch.first { it !is Launch.Opening } as Launch.Ready).browser
        withContext(Dispatchers.Main) {
            browser.store.setFlag(SettingKey.FINISHED_ONBOARDING, true)
            browser.store.setFlag(SettingKey.AUTO_OPEN_KEYBOARD, false)
        }
        startActivitySync(Intent(app, MainActivity::class.java).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK))
        waitForIdleSync()
        withContext(Dispatchers.Main) {
            fun open(name: String): Page {
                val id = requireNotNull(browser.openTab("$base/$name", TabOrigin.SEARCH, false))
                return requireNotNull(browser.shownPage.value).also { check(it.id == id) }
            }
            val page = open("first")
            page.state.first { it.title == "first" && !it.isLoading }
            val surface = page.view.value as ShellManager
            val contents = requireNotNull(surface.activeShell).webContents
            check(surface.isAttachedToWindow)
            page.load("$base/second")
            page.state.first { it.title == "second" && it.canGoBack && !it.isLoading }
            val other = open("other")
            other.state.first { it.title == "other" && !it.isLoading }
            check(requireNotNull(surface.activeShell).webContents !== contents)
            browser.showTab(page.id)
            check(requireNotNull(surface.activeShell).webContents === contents)
            check(page.goBack())
            page.state.first { it.title == "first" && it.canGoForward && !it.isLoading }
            browser.closeTab(other.id)
            check(page.goForward())
            page.state.first { it.title == "second" && !it.isLoading }
            val loads = page.state.value.loadCompletions
            page.reload()
            page.state.first { it.loadCompletions > loads }
            page.stop()
            browser.closeTab(page.id)
            check(browser.pageOf(page.id) == null)
        }
    }
}
