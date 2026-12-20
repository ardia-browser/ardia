package com.ardia.android.system

import android.appwidget.AppWidgetManager
import android.content.Context
import android.util.Log
import androidx.datastore.preferences.core.emptyPreferences
import androidx.glance.appwidget.GlanceAppWidgetManager
import androidx.glance.appwidget.compose
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.Operation
import androidx.work.await
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import java.util.concurrent.TimeUnit
import kotlinx.coroutines.CancellationException

class SearchWidgetRetry(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val id = inputData.getInt(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
        if (!ArdiaWidgets.isSearchWidget(applicationContext, id)) return Result.success()
        val context = applicationContext
        val snapshot = SearchWidgetStyleStore.snapshot(context, id)
        val submitted = try {
            recoverSearchWidget(
                publishManaged = { ArdiaWidgets.publishSearch(context, id) },
                submitSnapshot = {
                    val manager = AppWidgetManager.getInstance(context)
                    val glanceId = GlanceAppWidgetManager(context).getGlanceIdBy(id)
                    val views = SearchWidget(snapshot.style).compose(
                        context, glanceId, manager.getAppWidgetOptions(id), state = emptyPreferences(),
                    )
                    if (!ArdiaWidgets.isSearchWidget(context, id)) return@recoverSearchWidget true
                    SearchWidgetStyleStore.submit(context, id, snapshot) {
                        manager.updateAppWidget(id, views)
                    }
                },
            )
        } catch (cancelled: CancellationException) {
            throw cancelled
        } catch (error: Exception) {
            Log.w("ArdiaWidgets", "Could not submit widget snapshot", error)
            false
        }
        return if (submitted) Result.success() else if (runAttemptCount < 4) Result.retry() else Result.failure()
    }

    companion object {
        suspend fun scheduleRecovery(context: Context, id: Int): Boolean {
            val operation = enqueue(context, id, replace = true) ?: return false
            return try {
                operation.await()
                true
            } catch (cancelled: CancellationException) {
                throw cancelled
            } catch (error: Exception) {
                Log.w("ArdiaWidgets", "Could not confirm widget recovery", error)
                false
            }
        }

        fun enqueue(context: Context, id: Int, replace: Boolean = false): Operation? {
            val request = OneTimeWorkRequestBuilder<SearchWidgetRetry>()
                .setInputData(workDataOf(AppWidgetManager.EXTRA_APPWIDGET_ID to id))
                .setInitialDelay(10, TimeUnit.SECONDS)
                .build()
            return try {
                val policy = if (replace) ExistingWorkPolicy.REPLACE else ExistingWorkPolicy.KEEP
                WorkManager.getInstance(context).enqueueUniqueWork("search-widget-$id", policy, request)
            } catch (error: IllegalStateException) {
                Log.w("ArdiaWidgets", "Could not schedule widget retry", error)
                null
            }
        }
    }
}

internal suspend fun recoverSearchWidget(
    publishManaged: suspend () -> Boolean,
    submitSnapshot: suspend () -> Boolean,
): Boolean {
    publishManaged()
    return submitSnapshot()
}
