package com.factoryapps.backgroundtimer

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import org.json.JSONObject

class TimerActionReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val state = TimerStatePrefs.get(context)
        val snapshot = state.snapshot() ?: return
        val now = System.currentTimeMillis()
        val status = snapshot.optString("status")
        val action = intent.action ?: return

        when (action) {
            TimerForegroundService.ACTION_PAUSE -> if (status == "running") {
                val duration = snapshot.optLong("phaseDurationMs")
                val started = snapshot.optLong("phaseStartedAtMs", now)
                snapshot.put("pausedRemainingMs", (started + duration - now).coerceAtLeast(0L))
                snapshot.put("status", "paused").put("phaseStartedAtMs", JSONObject.NULL)
                snapshot.put("eyeBreakPausedRemainingMs", remainingTo(snapshot.optLong("eyeBreakAnchorMs", now) + snapshot.optJSONObject("config")?.optLong("eyeBreakIntervalMs", 0L).orZero(), now))
            }
            TimerForegroundService.ACTION_RESUME -> if (status == "paused") {
                val remaining = snapshot.optLong("pausedRemainingMs", snapshot.optLong("phaseDurationMs"))
                snapshot.put("status", "running").put("phaseStartedAtMs", now - (snapshot.optLong("phaseDurationMs") - remaining))
                snapshot.put("pausedRemainingMs", JSONObject.NULL)
            }
            TimerForegroundService.ACTION_SKIP -> skip(snapshot, now)
            TimerForegroundService.ACTION_STOP -> reset(snapshot, now)
            else -> return
        }

        snapshot.put("revision", snapshot.optLong("revision") + 1)
        snapshot.put("updatedAtMs", now)
        snapshot.put("lastReconciledAtMs", now)
        state.saveSnapshot(snapshot)
        state.setPendingAction(action.substringAfterLast('.').lowercase())
        TimerAlarmScheduler.cancelAll(context)
        if (snapshot.optString("status") == "running") {
            context.startForegroundService(Intent(context, TimerForegroundService::class.java).setAction(TimerForegroundService.ACTION_REFRESH))
        } else if (snapshot.optString("status") == "paused") {
            context.startForegroundService(Intent(context, TimerForegroundService::class.java).setAction(TimerForegroundService.ACTION_REFRESH))
        } else {
            context.stopService(Intent(context, TimerForegroundService::class.java))
            context.getSystemService(android.app.NotificationManager::class.java).cancel(TimerNotifications.NOTIFICATION_ID)
        }
        TimerNotifications.signalApp(context)
    }

    private fun skip(snapshot: JSONObject, now: Long) {
        val phase = snapshot.optString("phase", "focus")
        val config = snapshot.optJSONObject("config") ?: JSONObject()
        val cycle = snapshot.optInt("currentCycle", 1)
        val total = config.optInt("totalCycles", 1).coerceAtLeast(1)
        val duration = snapshot.optLong("phaseDurationMs")
        val wasRunning = snapshot.optString("status") == "running"
        val startedAt = if (snapshot.optString("status") == "paused") {
            now - (duration - snapshot.optLong("pausedRemainingMs", duration))
        } else snapshot.optLong("phaseStartedAtMs", now)
        val log = snapshot.optJSONArray("completedPhasesLog") ?: org.json.JSONArray()
        log.put(JSONObject().put("kind", phase).put("cycle", cycle)
            .put("startedAtMs", startedAt).put("completedAtMs", now)
            .put("durationMs", if (wasRunning) (now - startedAt).coerceAtLeast(0L) else
                (duration - snapshot.optLong("pausedRemainingMs", duration)).coerceAtLeast(0L))
            .put("wasSkipped", true))
        snapshot.put("completedPhasesLog", log)
        if (phase == "focus" && cycle >= total) {
            snapshot.put("status", "completed").put("phaseStartedAtMs", JSONObject.NULL).put("pausedRemainingMs", JSONObject.NULL)
            return
        }
        val nextPhase: String
        val nextCycle: Int
        when (phase) {
            "focus" -> {
                val longEvery = config.optInt("cyclesBeforeLongBreak", 4).coerceAtLeast(1)
                nextPhase = if (cycle % longEvery == 0) "longBreak" else "shortBreak"
                nextCycle = cycle
            }
            else -> { nextPhase = "focus"; nextCycle = cycle + 1 }
        }
        val duration = config.optLong(when (nextPhase) {
            "focus" -> "focusDurationMs"
            "longBreak" -> "longBreakDurationMs"
            else -> "shortBreakDurationMs"
        }, snapshot.optLong("phaseDurationMs"))
        snapshot.put("phase", nextPhase).put("currentCycle", nextCycle)
            .put("phaseDurationMs", duration)
            .put("phaseStartedAtMs", if (wasRunning && config.optBoolean("autoAdvance", true)) now else JSONObject.NULL)
            .put("pausedRemainingMs", if (wasRunning && config.optBoolean("autoAdvance", true)) JSONObject.NULL else duration)
            .put("status", if (wasRunning && config.optBoolean("autoAdvance", true)) "running" else "paused")
            .put("eyeBreakAnchorMs", if (nextPhase == "focus" && wasRunning && config.optBoolean("eyeBreakEnabled")) now else JSONObject.NULL)
            .put("eyeBreakPausedRemainingMs", if (nextPhase == "focus" && (!wasRunning || !config.optBoolean("autoAdvance", true)) && config.optBoolean("eyeBreakEnabled")) config.optLong("eyeBreakIntervalMs") else JSONObject.NULL)
            .put("eyeBreakRestPausedRemainingMs", JSONObject.NULL)
            .put("activeEyeBreakEndsAtMs", JSONObject.NULL)
    }

    private fun reset(snapshot: JSONObject, now: Long) {
        val config = snapshot.optJSONObject("config") ?: JSONObject()
        snapshot.put("status", "idle").put("phase", "focus").put("currentCycle", 1)
            .put("phaseDurationMs", config.optLong("focusDurationMs", snapshot.optLong("phaseDurationMs")))
            .put("phaseStartedAtMs", JSONObject.NULL).put("pausedRemainingMs", JSONObject.NULL)
            .put("eyeBreakAnchorMs", JSONObject.NULL).put("activeEyeBreakEndsAtMs", JSONObject.NULL)
            .put("eyeBreakPausedRemainingMs", JSONObject.NULL).put("eyeBreakRestPausedRemainingMs", JSONObject.NULL)
            .put("completedPhasesLog", org.json.JSONArray())
    }

    private fun remainingTo(target: Long, now: Long): Long = (target - now).coerceAtLeast(0L)
    private fun Long?.orZero(): Long = this ?: 0L
}
