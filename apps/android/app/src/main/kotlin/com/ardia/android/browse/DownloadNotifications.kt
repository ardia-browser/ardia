package com.ardia.android.browse

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import androidx.core.app.NotificationCompat
import androidx.core.app.NotificationManagerCompat
import com.ardia.android.ArdiaRustApp
import com.ardia.android.Launch
import com.ardia.android.system.IncomingLinks
import com.ardia.appmodel.SystemLink
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.atomic.AtomicInteger

internal class DownloadNotificationGate(private val nowMs: () -> Long) {
    private data class Shown(val atMs: Long, val percent: Int, val totalKnown: Boolean)

    private val shown = ConcurrentHashMap<Long, Shown>()

    fun shouldPost(id: Long, receivedBytes: Long, totalBytes: Long?): Boolean {
        val percent = percentOf(receivedBytes, totalBytes)
        val known = totalBytes != null && totalBytes > 0
        val now = nowMs()
        val previous = shown[id]
        val post = previous == null ||
            percent != previous.percent ||
            (percent < 0 && previous.percent >= 0) ||
            (!previous.totalKnown && known) ||
            now - previous.atMs >= MIN_INTERVAL_MS
        if (post) shown[id] = Shown(now, percent, known)
        return post
    }

    fun forget(id: Long) {
        shown.remove(id)
    }

    companion object {
        const val MIN_INTERVAL_MS = 500L

        fun percentOf(receivedBytes: Long, totalBytes: Long?): Int {
            if (totalBytes == null || totalBytes <= 0) return -1
            val received = receivedBytes.coerceAtLeast(0)
            if (received >= totalBytes) return 100
            return (received.toDouble() / totalBytes.toDouble() * 100).toInt().coerceIn(0, 100)
        }
    }
}

internal fun downloadBytesLabel(bytes: Long): String {
    val value = bytes.coerceAtLeast(0)
    return when {
        value < 1_024 -> "$value B"
        value < 1_024 * 1_024 -> trimDecimal(value / 1_024.0) + " KB"
        value < 1_024L * 1_024 * 1_024 -> trimDecimal(value / (1_024.0 * 1_024)) + " MB"
        else -> trimDecimal(value / (1_024.0 * 1_024 * 1_024)) + " GB"
    }
}

private fun trimDecimal(value: Double): String {
    val text = String.format(java.util.Locale.US, "%.1f", value)
    return if (text.endsWith(".0")) text.dropLast(2) else text
}

internal fun downloadDisplayName(fileName: String): String {
    val cleaned = fileName.filterNot { it.code < 0x20 || it.code == 0x7F || it.code in 0x202A..0x202E || it.code in 0x2066..0x2069 }
    return cleaned.trim().take(MAX_NAME_LENGTH).ifBlank { "Download" }
}

private const val MAX_NAME_LENGTH = 120

class DownloadNotifications internal constructor(
    private val context: Context,
    private val gate: DownloadNotificationGate = DownloadNotificationGate { System.currentTimeMillis() },
) {
    private val manager: NotificationManager? get() = context.getSystemService(NotificationManager::class.java)
    private val ids = ConcurrentHashMap<Long, Int>()
    private val nextId = AtomicInteger(FIRST_NOTIFICATION_ID)
    private val channelReady = java.util.concurrent.atomic.AtomicBoolean(false)
    private class Completed(val id: Long, val fileName: String, val failed: Boolean) {
        var posted: Boolean = false
    }

    private val completionLock = Any()
    private val pendingCompletions = LinkedHashMap<Long, Completed>()

    init {
        clearStaleProgress()
    }

    private fun clearStaleProgress() {
        runCatching {
            manager?.activeNotifications?.forEach { shown ->
                val ongoing = shown.notification.flags and Notification.FLAG_ONGOING_EVENT != 0
                if (shown.id >= FIRST_NOTIFICATION_ID && ongoing) manager?.cancel(shown.id)
            }
        }
    }

    private fun notificationsEnabled(): Boolean =
        runCatching { NotificationManagerCompat.from(context).areNotificationsEnabled() }.getOrDefault(true)

    fun started(id: Long, fileName: String, totalBytes: Long?, isPrivate: Boolean) {
        if (isPrivate) return
        synchronized(completionLock) { pendingCompletions.remove(id) }
        announcementId(id)
        gate.forget(id)
        post(id, build(id, fileName, receivedBytes = 0, totalBytes = totalBytes, ongoing = true))
    }

    fun progress(id: Long, fileName: String, receivedBytes: Long, totalBytes: Long?, isPrivate: Boolean) {
        if (isPrivate) return
        if (!gate.shouldPost(id, receivedBytes, totalBytes)) return
        post(id, build(id, fileName, receivedBytes, totalBytes, ongoing = true))
    }

    fun progressNow(id: Long, fileName: String, receivedBytes: Long, totalBytes: Long?, isPrivate: Boolean) {
        if (isPrivate) return
        gate.forget(id)
        gate.shouldPost(id, receivedBytes, totalBytes)
        post(id, build(id, fileName, receivedBytes, totalBytes, ongoing = true))
    }

    fun repostCompleted() {
        synchronized(completionLock) {
            for (completed in pendingCompletions.values) {
                if (!completed.posted) {
                    postCompleted(completed)
                    completed.posted = true
                }
            }
        }
    }

    fun finished(id: Long, fileName: String, isPrivate: Boolean, failed: Boolean) {
        if (isPrivate) {
            withdraw(id)
            return
        }
        synchronized(completionLock) {
            val completed = Completed(id, fileName, failed)
            pendingCompletions[id] = completed
            while (pendingCompletions.size > MAX_PENDING_COMPLETIONS) {
                pendingCompletions.remove(pendingCompletions.keys.first())
            }
            if (notificationsEnabled()) {
                postCompleted(completed)
                completed.posted = true
            }
        }
        forget(id)
    }

    private fun postCompleted(completed: Completed) {
        val notificationId = announcementId(completed.id)
        ensureChannel()
        val name = downloadDisplayName(completed.fileName)
        val notification = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(if (completed.failed) android.R.drawable.stat_sys_warning else android.R.drawable.stat_sys_download_done)
            .setContentTitle(name)
            .setContentText(if (completed.failed) "Couldn't save" else "Saved to Downloads")
            .setContentIntent(openIntent())
            .setOngoing(false)
            .setAutoCancel(true)
            .setOnlyAlertOnce(true)
            .build()
        deliver(notificationId, notification)
    }

    fun cancelled(id: Long, isPrivate: Boolean) {
        withdraw(id)
    }

    private fun announcementId(id: Long): Int = ids.computeIfAbsent(id) { nextId.getAndIncrement() }

    private fun forget(id: Long) {
        gate.forget(id)
        ids.remove(id)
    }

    private fun withdraw(id: Long) {
        gate.forget(id)
        ids.remove(id)?.let { manager?.cancel(it) }
    }

    private fun post(id: Long, notification: Notification) {
        deliver(announcementId(id), notification)
    }

    private fun deliver(notificationId: Int, notification: Notification) {
        ensureChannel()
        manager?.notify(notificationId, notification)
    }

    private fun ensureChannel() {
        if (!channelReady.compareAndSet(false, true)) return
        manager?.createNotificationChannel(
            NotificationChannel(CHANNEL, "Downloads", NotificationManager.IMPORTANCE_LOW).apply {
                description = "Download progress"
                setShowBadge(false)
            },
        )
    }

    private fun openIntent(): PendingIntent {
        val intent = IncomingLinks.intentFor(context, SystemLink.Downloads)
        return PendingIntent.getActivity(context, OPEN_REQUEST, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }

    private fun cancelIntent(id: Long): PendingIntent {
        val intent = Intent(context, DownloadCancelReceiver::class.java)
            .putExtra(DownloadCancelReceiver.DOWNLOAD_ID, id)
            .putExtra(DownloadCancelReceiver.LAUNCH_TOKEN, launchToken)
        val requestCode = (id % Int.MAX_VALUE).toInt() xor (launchToken.hashCode() and Int.MAX_VALUE)
        return PendingIntent.getBroadcast(context, requestCode, intent, PendingIntent.FLAG_IMMUTABLE or PendingIntent.FLAG_UPDATE_CURRENT)
    }

    private fun build(id: Long, fileName: String, receivedBytes: Long, totalBytes: Long?, ongoing: Boolean): Notification {
        val percent = DownloadNotificationGate.percentOf(receivedBytes, totalBytes)
        val name = downloadDisplayName(fileName)
        val text = when {
            percent >= 0 -> "$percent% · ${downloadBytesLabel(receivedBytes)} of ${downloadBytesLabel(totalBytes ?: 0)}"
            receivedBytes > 0 -> downloadBytesLabel(receivedBytes) + " downloaded"
            else -> "Starting…"
        }
        val builder = NotificationCompat.Builder(context, CHANNEL)
            .setSmallIcon(android.R.drawable.stat_sys_download)
            .setContentTitle(name)
            .setContentText(text)
            .setContentIntent(openIntent())
            .setOngoing(ongoing)
            .setOnlyAlertOnce(true)
            .setProgress(if (percent >= 0) 100 else 0, if (percent >= 0) percent else 0, percent < 0)
        if (ongoing) {
            builder.addAction(
                NotificationCompat.Action.Builder(android.R.drawable.ic_menu_close_clear_cancel, "Cancel", cancelIntent(id)).build(),
            )
        }
        if (percent >= 0) {
            if (Build.VERSION.SDK_INT >= 36) {
                builder
                    .setStyle(NotificationCompat.ProgressStyle().addProgressSegment(NotificationCompat.ProgressStyle.Segment(100)).setProgress(percent))
                    .setRequestPromotedOngoing(true)
            }
        }
        return builder.build()
    }

    companion object {
        private const val CHANNEL = "downloads"
        private const val FIRST_NOTIFICATION_ID = 171_000
        private const val OPEN_REQUEST = 171_001
        private const val MAX_PENDING_COMPLETIONS = 16
        private val launchToken: String = java.util.UUID.randomUUID().toString()

        internal fun acceptsLaunch(token: String?): Boolean = token != null && token == launchToken
    }
}

class DownloadCancelReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (!DownloadNotifications.acceptsLaunch(intent.getStringExtra(LAUNCH_TOKEN))) return
        val id = intent.getLongExtra(DOWNLOAD_ID, -1L)
        if (id < 0) return
        val app = context.applicationContext as? ArdiaRustApp ?: return
        val browser = (app.launch.value as? Launch.Ready)?.browser ?: return
        browser.downloads.cancel(id)
    }

    companion object {
        const val DOWNLOAD_ID = "com.ardia.android.DOWNLOAD_ID"
        const val LAUNCH_TOKEN = "com.ardia.android.LAUNCH_TOKEN"
    }
}
