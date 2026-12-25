package com.ardia.browser

import java.util.concurrent.CountDownLatch
import kotlin.coroutines.CoroutineContext
import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Runnable
import kotlinx.coroutines.flow.first
import kotlinx.coroutines.runBlocking
import kotlinx.coroutines.withTimeout
import org.junit.Assert.assertEquals
import org.junit.Assert.assertFalse
import org.junit.Assert.assertTrue
import org.junit.Test
import org.junit.runner.RunWith
import org.robolectric.RobolectricTestRunner
import org.robolectric.RuntimeEnvironment
import org.robolectric.annotation.Config

@RunWith(RobolectricTestRunner::class)
@Config(sdk = [34])
class SystemDownloadsSessionTest {
    private class EndingEngine : DownloadSessions {
        var live = true
        var listener: ((String) -> Unit)? = null

        override fun privateCookieHeader(url: String, session: String): String? = null

        override fun isPrivateSessionLive(session: String): Boolean = live

        override fun addPrivateSessionEndListener(listener: (String) -> Unit): AutoCloseable {
            this.listener = listener
            return AutoCloseable { this.listener = null }
        }
    }

    private class HeldDispatcher : CoroutineDispatcher() {
        private val held = ArrayDeque<Runnable>()

        override fun dispatch(context: CoroutineContext, block: Runnable) {
            held += block
        }

        fun release() {
            while (held.isNotEmpty()) held.removeFirst().run()
        }
    }

    private class ScopeRecorder : DownloadTransport {
        val ended = mutableListOf<String>()

        override fun open(url: String, headers: Map<String, String>, call: DownloadCall): DownloadResponse = throw DownloadRefused(DownloadFailure.Server)

        override fun endConnectionScope(scope: String) {
            ended += scope
        }
    }

    private fun download(session: String?) = PageDownload(
        url = "blob:https://a.example/1",
        fileName = "a.txt",
        mimeType = "text/plain",
        contentLength = 1,
        userAgent = null,
        contentDisposition = null,
        referer = null,
        isPrivate = true,
        privateSession = session,
        source = DownloadSource { throw DownloadRefused(DownloadFailure.Server) },
    )

    @Test
    fun aSessionToldItIsEndingTakesNoNewDownloadEvenWhileTheEngineStillCallsItLive() {
        val engine = EndingEngine()
        val downloads = SystemDownloads(RuntimeEnvironment.getApplication(), sessions = engine)
        assertTrue(downloads.start(download("s1")) is DownloadStart.Started)
        val listener = engine.listener ?: error("SystemDownloads listens for session ends")
        listener("s1")
        assertTrue(engine.live)
        assertEquals(DownloadStart.Refused(DownloadFailure.PrivateSessionEnded), downloads.start(download("s1")))
        assertTrue(downloads.start(download("s2")) is DownloadStart.Started)
    }

    @Test
    fun aPrivateDownloadStillWaitingWhenItsSessionEndsIsReportedAsEndedNotCancelled() = repeat(50) {
        val engine = EndingEngine()
        val downloads = SystemDownloads(RuntimeEnvironment.getApplication(), sessions = engine, maxRunning = 1)
        val running = CountDownLatch(1)
        val release = CountDownLatch(1)
        val held = DownloadSource {
            running.countDown()
            release.await()
            throw DownloadRefused(DownloadFailure.Server)
        }
        downloads.start(download("s1").copy(source = held))
        running.await()
        val waiting = downloads.start(download("s2")) as DownloadStart.Started
        engine.listener!!("s2")
        val ended = runBlocking { withTimeout(10_000) { downloads.identifiedOutcomes.first() } }
        release.countDown()
        assertEquals(IdentifiedOutcome(waiting.id, DownloadOutcome.Failed("a.txt", DownloadFailure.PrivateSessionEnded, isPrivate = true)), ended)
    }

    @Test
    fun aDownloadThatEndsBeforeItsJobStartsIsForgottenWithItsForm() {
        val engine = EndingEngine()
        val transport = ScopeRecorder()
        val dispatcher = HeldDispatcher()
        val downloads = SystemDownloads(RuntimeEnvironment.getApplication(), transport = transport, sessions = engine, dispatcher = dispatcher)
        val form = PostedForm("month=1".toByteArray(), "text/plain", "https://a.example", "https://a.example/")
        val cancelled = downloads.start(download(null).copy(form = form)) as DownloadStart.Started
        val ended = downloads.start(download("s1").copy(form = form)) as DownloadStart.Started
        assertTrue(downloads.isTracking(cancelled.id) && downloads.isTracking(ended.id))
        downloads.cancel(cancelled.id)
        engine.listener!!("s1")
        dispatcher.release()
        assertFalse(downloads.isTracking(cancelled.id))
        assertFalse(downloads.isTracking(ended.id))
        assertEquals(emptyList<DownloadProgress>(), downloads.active.value)
        assertEquals(listOf("s1", "unbound-private-${cancelled.id}"), transport.ended)
        assertEquals(CancelledDownload(cancelled.id, isPrivate = true), runBlocking { withTimeout(10_000) { downloads.cancellations.first() } })
    }

    @Test
    fun onlyTheLastSessionsAreRemembered() {
        val engine = EndingEngine()
        val downloads = SystemDownloads(RuntimeEnvironment.getApplication(), sessions = engine)
        downloads.start(download("s0"))
        repeat(40) { engine.listener!!("old$it") }
        assertEquals(DownloadStart.Refused(DownloadFailure.PrivateSessionEnded), downloads.start(download("old39")))
        assertTrue(downloads.start(download("old0")) is DownloadStart.Started)
    }
}
