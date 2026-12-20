package com.factoryapps.backgroundtimer

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.os.Build
import android.os.IBinder
import org.json.JSONObject

internal object TimerNotifications {
    const val CHANNEL_TIMER = "pomodoro_timer"
    const val CHANNEL_ALERTS = "pomodoro_alerts"
    const val NOTIFICATION_ID = 6101

    fun ensureChannel(context: Context) {
        val manager = context.getSystemService(NotificationManager::class.java)
        manager.createNotificationChannel(NotificationChannel(CHANNEL_TIMER, "Running timer", NotificationManager.IMPORTANCE_LOW).apply {
            description = "Ongoing Pomodoro timer and controls"
            setShowBadge(false)
        })
        manager.createNotificationChannel(NotificationChannel(CHANNEL_ALERTS, "Timer alerts", NotificationManager.IMPORTANCE_HIGH).apply {
            description = "Pomodoro phase and eye-break alerts"
        })
    }

    fun showAlert(context: Context, title: String, body: String, id: Int) {
        val notification = Notification.Builder(context, CHANNEL_ALERTS)
            .setSmallIcon(android.R.drawable.ic_lock_idle_alarm)
            .setContentTitle(title).setContentText(body)
            .setCategory(Notification.CATEGORY_ALARM).setAutoCancel(true)
            .setVisibility(Notification.VISIBILITY_PUBLIC).build()
        context.getSystemService(NotificationManager::class.java).notify(id, notification)
    }

    fun signalApp(context: Context) {
        context.sendBroadcast(Intent("com.factoryapps.backgroundtimer.STATE_CHANGED").setPackage(context.packageName))
    }
}

class TimerForegroundService : Service() {
    companion object {
        const val ACTION_START = "com.factoryapps.backgroundtimer.START"
        const val ACTION_REFRESH = "com.factoryapps.backgroundtimer.REFRESH"
        const val ACTION_PAUSE = "com.factoryapps.backgroundtimer.PAUSE"
        const val ACTION_RESUME = "com.factoryapps.backgroundtimer.RESUME"
        const val ACTION_SKIP = "com.factoryapps.backgroundtimer.SKIP"
        const val ACTION_STOP = "com.factoryapps.backgroundtimer.STOP"
    }

    private val stateChanged = object : BroadcastReceiver() {
        override fun onReceive(context: Context, intent: Intent) { updateNotification() }
    }

    override fun onCreate() {
        super.onCreate()
        TimerNotifications.ensureChannel(this)
        val filter = IntentFilter("com.factoryapps.backgroundtimer.STATE_CHANGED")
        if (Build.VERSION.SDK_INT >= 33) registerReceiver(stateChanged, filter, RECEIVER_NOT_EXPORTED) else registerReceiver(stateChanged, filter)
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (intent?.action == ACTION_STOP) {
            stopForeground(STOP_FOREGROUND_REMOVE)
            stopSelf()
            return START_NOT_STICKY
        }
        startForeground(TimerNotifications.NOTIFICATION_ID, buildNotification())
        return START_STICKY
    }

    override fun onTaskRemoved(rootIntent: Intent?) {
        // START_STICKY + independent AlarmManager events preserve the session after Recents swipe-away.
        super.onTaskRemoved(rootIntent)
    }

    override fun onDestroy() {
        runCatching { unregisterReceiver(stateChanged) }
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    private fun updateNotification() {
        val manager = getSystemService(NotificationManager::class.java)
        val snapshot = TimerStatePrefs.get(this).snapshot()
        if (snapshot?.optString("status") != "running" && snapshot?.optString("status") != "paused") {
            manager.cancel(TimerNotifications.NOTIFICATION_ID)
            stopSelf()
            return
        }
        manager.notify(TimerNotifications.NOTIFICATION_ID, buildNotification())
    }

    private fun buildNotification(): Notification {
        val snapshot = TimerStatePrefs.get(this).snapshot() ?: JSONObject()
        val status = snapshot.optString("status", "idle")
        val phase = snapshot.optString("phase", "focus").replaceFirstChar { it.uppercase() }
        val cycle = snapshot.optInt("currentCycle", 1)
        val duration = snapshot.optLong("phaseDurationMs", 0L)
        val started = snapshot.optLong("phaseStartedAtMs", 0L)
        val remaining = snapshot.optLong("pausedRemainingMs", duration).let { paused ->
            if (status == "running") (started + duration - System.currentTimeMillis()).coerceAtLeast(0L) else paused
        }
        val builder = Notification.Builder(this, TimerNotifications.CHANNEL_TIMER)
            .setSmallIcon(android.R.drawable.ic_lock_idle_alarm)
            .setContentTitle("$phase · cycle $cycle")
            .setContentText(if (status == "paused") "Paused · ${remaining / 60_000} min remaining" else "Timer running")
            .setCategory(Notification.CATEGORY_STOPWATCH)
            .setOngoing(true).setOnlyAlertOnce(true)
            .setVisibility(Notification.VISIBILITY_PUBLIC)
            .addAction(action(if (status == "paused") ACTION_RESUME else ACTION_PAUSE, if (status == "paused") "Resume" else "Pause", 1))
            .addAction(action(ACTION_SKIP, "Skip", 2))
            .addAction(action(ACTION_STOP, "Stop / Reset", 3))
        if (status == "running" && started > 0) {
            builder.setUsesChronometer(true).setChronometerCountDown(true).setWhen(started + duration)
        }
        return builder.build()
    }

    private fun action(action: String, label: String, requestCode: Int): Notification.Action {
        val intent = Intent(this, TimerActionReceiver::class.java).setAction(action)
        val pending = PendingIntent.getBroadcast(this, requestCode, intent, PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE)
        return Notification.Action.Builder(null, label, pending).build()
    }
}
