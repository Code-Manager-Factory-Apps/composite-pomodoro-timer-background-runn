package com.factoryapps.backgroundtimer

import android.content.Context
import android.content.SharedPreferences
import org.json.JSONArray
import org.json.JSONObject

/** Device-protected state lets alarms and boot recovery work before first unlock. */
internal class TimerStatePrefs private constructor(private val prefs: SharedPreferences) {
    companion object {
        private const val STORE = "background_timer_v1"
        private const val SNAPSHOT = "snapshot"
        private const val EVENTS = "events"
        private const val ACTION = "pending_action"

        fun get(context: Context): TimerStatePrefs {
            val safeContext = context.createDeviceProtectedStorageContext()
            return TimerStatePrefs(safeContext.getSharedPreferences(STORE, Context.MODE_PRIVATE))
        }
    }

    @Synchronized fun snapshot(): JSONObject? = prefs.getString(SNAPSHOT, null)?.let {
        runCatching { JSONObject(it) }.getOrNull()
    }

    @Synchronized fun saveSnapshot(snapshot: JSONObject) {
        prefs.edit().putString(SNAPSHOT, snapshot.toString()).commit()
    }

    @Synchronized fun events(): JSONArray = runCatching {
        JSONArray(prefs.getString(EVENTS, "[]"))
    }.getOrDefault(JSONArray())

    @Synchronized fun saveEvents(events: JSONArray) {
        prefs.edit().putString(EVENTS, events.toString()).commit()
    }

    @Synchronized fun clearEvents() { prefs.edit().remove(EVENTS).commit() }

    @Synchronized fun setPendingAction(action: String) {
        prefs.edit().putString(ACTION, action).commit()
    }

    @Synchronized fun takePendingAction(): String? {
        val action = prefs.getString(ACTION, null)
        prefs.edit().remove(ACTION).commit()
        return action
    }

}
