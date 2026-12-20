package com.factoryapps.backgroundtimer

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.os.Build
import org.json.JSONArray

/** Android suppresses this receiver after explicit Force Stop until the user launches the app. */
class TimerBootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action !in setOf(
                Intent.ACTION_BOOT_COMPLETED,
                Intent.ACTION_LOCKED_BOOT_COMPLETED,
                Intent.ACTION_MY_PACKAGE_REPLACED
            )) return
        val state = TimerStatePrefs.get(context)
        val snapshot = state.snapshot() ?: return
        if (snapshot.optString("status") != "running") return

        val now = System.currentTimeMillis()
        val phaseStart = if (snapshot.isNull("phaseStartedAtMs")) Long.MAX_VALUE else snapshot.optLong("phaseStartedAtMs", Long.MAX_VALUE)
        val phaseEnd = if (phaseStart == Long.MAX_VALUE) Long.MAX_VALUE else
            phaseStart.saturatingAdd(snapshot.optLong("phaseDurationMs", 0L))
        val savedEvents = state.events()
        val futureEvents = JSONArray()
        var missedEyeBreak = false
        for (i in 0 until savedEvents.length()) {
            val event = savedEvents.optJSONObject(i) ?: continue
            if (event.optLong("triggerAtMs", Long.MAX_VALUE) <= now) {
                if (event.optString("kind").startsWith("eyeBreak", ignoreCase = true)) missedEyeBreak = true
            } else futureEvents.put(event)
        }
        if (now >= phaseEnd) {
            TimerNotifications.ensureChannel(context)
            TimerNotifications.showAlert(
                context,
                "Timer phase ended",
                "Your timer ended while the device was restarting. Open the app to reconcile the session.",
                phaseEnd.hashCode()
            )
            state.setPendingAction("bootCatchUp")
        } else if (missedEyeBreak) {
            TimerNotifications.ensureChannel(context)
            TimerNotifications.showAlert(context, "20-20-20 reminder", "A screen rest became due while the device was restarting.", now.hashCode())
        }
        state.saveEvents(futureEvents)
        TimerAlarmScheduler.replace(context, futureEvents)
        if (now < phaseEnd) {
            try {
                val serviceIntent = Intent(context, TimerForegroundService::class.java).setAction(TimerForegroundService.ACTION_START)
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) context.startForegroundService(serviceIntent) else context.startService(serviceIntent)
            } catch (_: RuntimeException) {
                // AlarmManager and persisted wall-clock state remain authoritative if the OS defers the service.
            }
        }
        TimerNotifications.signalApp(context)
    }
}

private fun Long.saturatingAdd(other: Long): Long =
    if (other > 0 && this > Long.MAX_VALUE - other) Long.MAX_VALUE else this + other
