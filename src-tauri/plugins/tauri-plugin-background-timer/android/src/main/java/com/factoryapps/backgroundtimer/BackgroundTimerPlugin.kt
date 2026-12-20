package com.factoryapps.backgroundtimer

import android.app.Activity
import android.app.AlarmManager
import android.content.Context
import android.content.Intent
import android.os.Build
import app.tauri.annotation.Command
import app.tauri.annotation.InvokeArg
import app.tauri.annotation.TauriPlugin
import app.tauri.plugin.Invoke
import app.tauri.plugin.JSObject
import app.tauri.plugin.Plugin
import org.json.JSONArray
import org.json.JSONObject

/** Native entry points for the Tauri plugin command adapter. Inputs are serialized Rust model JSON. */
@InvokeArg
internal class SyncTimerArgs {
    lateinit var snapshot: String
    var events: String = "[]"
}

@TauriPlugin
class BackgroundTimerPlugin(private val activity: Activity) : Plugin(activity) {
    @Command
    fun sync(invoke: Invoke) {
        val args = invoke.parseArgs(SyncTimerArgs::class.java)
        try {
            BackgroundTimerNative.persistSnapshot(activity, args.snapshot)
            BackgroundTimerNative.scheduleEvents(activity, args.events)
            val result = JSObject()
            result.put("ok", true)
            invoke.resolve(result)
        } catch (error: Exception) {
            invoke.reject(error.message ?: "Unable to persist or schedule timer")
        }
    }

    @Command
    fun cancel(invoke: Invoke) {
        BackgroundTimerNative.cancelEvents(activity)
        val result = JSObject()
        result.put("ok", true)
        invoke.resolve(result)
    }

    @Command
    fun takePendingAction(invoke: Invoke) {
        val result = JSObject()
        result.put("action", BackgroundTimerNative.pendingAction(activity))
        invoke.resolve(result)
    }

    @Command
    fun status(invoke: Invoke) {
        val result = JSObject()
        result.put("exactAlarmPermissionGranted", BackgroundTimerNative.exactAlarmPermissionGranted(activity))
        result.put("forceStopLimitation", BackgroundTimerNative.forceStopLimitation())
        invoke.resolve(result)
    }
}

internal object BackgroundTimerNative {
    @JvmStatic fun persistSnapshot(context: Context, snapshotJson: String) {
        val snapshot = JSONObject(snapshotJson)
        TimerStatePrefs.get(context).saveSnapshot(snapshot)
        if (snapshot.optString("status") == "running" || snapshot.optString("status") == "paused") {
            val intent = Intent(context, TimerForegroundService::class.java).setAction(TimerForegroundService.ACTION_START)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) context.startForegroundService(intent) else context.startService(intent)
        } else {
            context.stopService(Intent(context, TimerForegroundService::class.java))
            context.getSystemService(android.app.NotificationManager::class.java).cancel(TimerNotifications.NOTIFICATION_ID)
        }
    }

    @JvmStatic fun scheduleEvents(context: Context, eventsJson: String) {
        TimerAlarmScheduler.replace(context, JSONArray(eventsJson))
    }

    @JvmStatic fun cancelEvents(context: Context) { TimerAlarmScheduler.cancelAll(context) }

    @JvmStatic fun pendingAction(context: Context): String? = TimerStatePrefs.get(context).takePendingAction()

    @JvmStatic fun exactAlarmPermissionGranted(context: Context): Boolean {
        val alarms = context.getSystemService(AlarmManager::class.java)
        return Build.VERSION.SDK_INT < Build.VERSION_CODES.S || alarms.canScheduleExactAlarms()
    }

    /** Android does not notify apps of Force Stop; scheduled work is suppressed until the next launch. */
    @JvmStatic fun forceStopLimitation(): String =
        "Android Force Stop suppresses alarms, services, and boot broadcasts until the user launches the app again. Timer wall-clock state is reconciled on that launch, but alerts cannot arrive during Force Stop. A normal swipe away from Recents is supported."
}
