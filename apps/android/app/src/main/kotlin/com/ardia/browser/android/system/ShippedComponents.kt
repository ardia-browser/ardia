package com.ardia.browser.android.system

import android.appwidget.AppWidgetManager
import android.appwidget.AppWidgetProvider
import android.content.ComponentName
import android.content.Context
import android.content.Intent
import android.os.Bundle
import androidx.glance.appwidget.GlanceAppWidget
import androidx.glance.appwidget.GlanceAppWidgetReceiver
import com.ardia.android.system.ArdiaTileService
import com.ardia.android.system.ArdiaWidgets
import com.ardia.android.system.MacTabsWidget
import com.ardia.android.system.SearchWidgetRetry
import com.ardia.android.system.SearchWidgetStyleStore
import com.ardia.android.telemetry.Counted
import com.ardia.appmodel.SystemLink
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.launch

class SearchTileService : ArdiaTileService(SystemLink.Search(null), Counted.SearchTileTaps, 41)

class VoiceSearchTileService : ArdiaTileService(SystemLink.VoiceSearch, Counted.VoiceTileTaps, 42)

class IncognitoTileService : ArdiaTileService(SystemLink.Incognito, Counted.IncognitoTileTaps, 43)

class SearchWidgetReceiver : AppWidgetProvider() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_LOCALE_CHANGED) {
            val manager = AppWidgetManager.getInstance(context)
            val ids = manager.getAppWidgetIds(ComponentName(context, SearchWidgetReceiver::class.java))
            onUpdate(context, manager, ids)
            return
        }
        super.onReceive(context, intent)
    }

    override fun onUpdate(context: Context, appWidgetManager: AppWidgetManager, appWidgetIds: IntArray) {
        refresh(context, appWidgetIds)
    }

    override fun onAppWidgetOptionsChanged(context: Context, appWidgetManager: AppWidgetManager, appWidgetId: Int, newOptions: Bundle) {
        refresh(context, intArrayOf(appWidgetId))
    }

    override fun onDeleted(context: Context, appWidgetIds: IntArray) {
        if (appWidgetIds.isEmpty()) return
        val pending = goAsync()
        val app = context.applicationContext
        CoroutineScope(Dispatchers.IO).launch {
            try {
                for (id in appWidgetIds) {
                    SearchWidgetStyleStore.remove(app, id)
                    ArdiaWidgets.releaseSearchLock(id)
                }
            } finally {
                pending.finish()
            }
        }
    }

    private fun refresh(context: Context, appWidgetIds: IntArray) {
        if (appWidgetIds.isEmpty()) return
        val pending = goAsync()
        val app = context.applicationContext
        CoroutineScope(Dispatchers.Default).launch {
            try {
                for (id in appWidgetIds) {
                    if (!ArdiaWidgets.publishSearch(app, id)) SearchWidgetRetry.enqueue(app, id)
                }
            } finally {
                pending.finish()
            }
        }
    }
}

class MacTabsWidgetReceiver : GlanceAppWidgetReceiver() {
    override val glanceAppWidget: GlanceAppWidget = MacTabsWidget()
}
