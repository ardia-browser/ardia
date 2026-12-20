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
        if (ArdiaWidgets.publishSearch(applicationContext, id)) return Result.success()
        return if (runAttemptCount < 4) Result.retry() else Result.failure()
    }

    companion object {
        fun enqueue(context: Context, id: Int) {
            val request = OneTimeWorkRequestBuilder<SearchWidgetRetry>()
                .setInputData(workDataOf(AppWidgetManager.EXTRA_APPWIDGET_ID to id))
                .setInitialDelay(10, TimeUnit.SECONDS)
                .build()
            try {
                WorkManager.getInstance(context).enqueueUniqueWork("search-widget-$id", ExistingWorkPolicy.KEEP, request)
            } catch (error: IllegalStateException) {
                Log.w("ArdiaWidgets", "Could not schedule widget retry", error)
            }
        }
    }
}
