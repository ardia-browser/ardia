package com.ardia.android.system

import android.appwidget.AppWidgetManager
import android.content.Context
import android.util.Log
import androidx.work.CoroutineWorker
import androidx.work.ExistingWorkPolicy
import androidx.work.OneTimeWorkRequestBuilder
import androidx.work.WorkManager
import androidx.work.WorkerParameters
import androidx.work.workDataOf
import java.util.concurrent.TimeUnit

class SearchWidgetRetry(context: Context, params: WorkerParameters) : CoroutineWorker(context, params) {
    override suspend fun doWork(): Result {
        val id = inputData.getInt(AppWidgetManager.EXTRA_APPWIDGET_ID, AppWidgetManager.INVALID_APPWIDGET_ID)
        if (!ArdiaWidgets.isSearchWidget(applicationContext, id)) return Result.success()
        val style = SearchWidgetStyleStore.read(applicationContext, id)
        if (ArdiaWidgets.publishSearch(applicationContext, id) && SearchWidgetStyleStore.published(applicationContext, id, style)) {
            return Result.success()
        }
        return if (runAttemptCount < 4) Result.retry() else Result.failure()
    }

    companion object {
        fun enqueue(context: Context, id: Int, append: Boolean = false) {
            val request = OneTimeWorkRequestBuilder<SearchWidgetRetry>()
                .setInputData(workDataOf(AppWidgetManager.EXTRA_APPWIDGET_ID to id))
                .setInitialDelay(10, TimeUnit.SECONDS)
                .build()
            try {
                val policy = if (append) ExistingWorkPolicy.APPEND_OR_REPLACE else ExistingWorkPolicy.KEEP
                WorkManager.getInstance(context).enqueueUniqueWork("search-widget-$id", policy, request)
            } catch (error: IllegalStateException) {
                Log.w("ArdiaWidgets", "Could not schedule widget retry", error)
            }
        }
    }
}
