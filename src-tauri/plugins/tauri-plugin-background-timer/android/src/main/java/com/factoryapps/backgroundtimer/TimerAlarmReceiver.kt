package com.factoryapps.backgroundtimer

import android.app.AlarmManager
import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import org.json.JSONArray
import org.json.JSONObject

internal object TimerAlarmScheduler {
    const val ACTION_ALARM = "com.factoryapps.backgroundtimer.ALARM"
    const val EXTRA_EVENT = "event"

    fun cancelAll(context: Context) {
        val state = TimerStatePrefs.get(context)
        val alarms = context.getSystemService(AlarmManager::class.java)
        val events = state.events()
        for (index in 0 until events.length()) {
            val event = events.optJSONObject(index) ?: continue
            pendingIntent(context, event.optString("id")).let { alarms.cancel(it); it.cancel() }
        }
        state.clearEvents()
    }

    /** Events use the Rust ScheduledEvent JSON shape (id, kind, triggerAtMs, title, body). */
    fun replace(context: Context, events: JSONArray) {
        cancelAll(context)
        val state = TimerStatePrefs.get(context)
        val alarms = context.getSystemService(AlarmManager::class.java)
        val now = System.currentTimeMillis()
        val retained = JSONArray()
        for (index in 0 until events.length()) {
            val event = events.optJSONObject(index) ?: continue
            val id = event.optString("id")
            val trigger = event.optLong("triggerAtMs", 0L)
            if (id.isBlank() || trigger <= now) continue
            val receiverIntent = Intent(context, TimerAlarmReceiver::class.java)
                .setAction(ACTION_ALARM).putExtra(EXTRA_EVENT, event.toString())
            val pending = PendingIntent.getBroadcast(
                context, id.hashCode(), receiverIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            try {
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S && !alarms.canScheduleExactAlarms()) {
                    alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, trigger, pending)
                } else {
                    alarms.setExactAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, trigger, pending)
                }
            } catch (_: SecurityException) {
                // Permission can be revoked between checking and setting the alarm.
                alarms.setAndAllowWhileIdle(AlarmManager.RTC_WAKEUP, trigger, pending)
            }
            retained.put(event)
        }
        state.saveEvents(retained)
    }

    private fun pendingIntent(context: Context, id: String): PendingIntent = PendingIntent.getBroadcast(
        context,
        id.hashCode(),
        Intent(context, TimerAlarmReceiver::class.java).setAction(ACTION_ALARM),
        PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
    )
}

class TimerAlarmReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action != TimerAlarmScheduler.ACTION_ALARM) return
        val raw = intent.getStringExtra(TimerAlarmScheduler.EXTRA_EVENT) ?: return
        val event = runCatching { JSONObject(raw) }.getOrNull() ?: return
        val state = TimerStatePrefs.get(context)
        val id = event.optString("id")
        val remaining = JSONArray()
        val events = state.events()
        for (i in 0 until events.length()) {
            val saved = events.optJSONObject(i) ?: continue
            if (saved.optString("id") != id) remaining.put(saved)
        }
        state.saveEvents(remaining)
        TimerNotifications.ensureChannel(context)
        TimerNotifications.showAlert(context, event.optString("title", "Timer alert"), event.optString("body"), id.hashCode())
        try {
            context.startForegroundService(Intent(context, TimerForegroundService::class.java).setAction(TimerForegroundService.ACTION_REFRESH))
        } catch (_: RuntimeException) {
            // The wall-clock event and alert have already been handled; the app can refresh notification state later.
        }
        state.setPendingAction("alarm:${event.optString("kind")}")
        TimerNotifications.signalApp(context)
    }
}
