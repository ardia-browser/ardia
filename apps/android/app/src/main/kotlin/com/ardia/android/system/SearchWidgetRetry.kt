package com.ardia.android.system

import android.appwidget.AppWidgetManager
import android.content.Context
import android.util.Log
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

internal suspend fun recoverSearchWidget(lookup: () -> Boolean, publish: suspend () -> Boolean): Boolean {
    val bound = try {
        lookup()
    } catch (cancelled: CancellationException) {
        throw cancelled
    } catch (_: Exception) {
        return false
    }
    return !bound || publish()
}

class SearchWidgetRetry(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val id = inputData.getInt(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
        val complete = recoverSearchWidget(
            lookup = { ArdiaWidgets.lookupSearchWidget(applicationContext, id) },
            publish = { ArdiaWidgets.publishSearch(applicationContext, id) },
        )
        return if (complete) Result.success() else if (runAttemptCount < 4) Result.retry() else Result.failure()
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
