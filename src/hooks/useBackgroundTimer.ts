import { invoke, isTauri } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import { chimeEngine, type ChimeKind } from '../audio/chimeEngine.ts';
import { createCustomTimerSnapshot, createTimerSnapshot, TIMER_PRESETS } from '../core/presets.ts';
import { buildScheduledEvents } from '../core/schedulePlanner.ts';
import {
  acknowledgeEyeBreak,
  getRemainingMs,
  pause,
  reconcile,
  reset,
  resume,
  skip,
  start,
} from '../core/timerEngine.ts';
import type {
  CompletedTimerEvent,
  PresetId,
  ScheduledEvent,
  TimerConfig,
  TimerPhase,
  TimerSnapshot,
} from '../core/types.ts';
import {
  storage,
  type HistoryEntry,
  type JsonObject,
  type SettingsRecord,
  type TimerSnapshot as StorageSnapshot,
} from '../storage/index.ts';

export interface AppSettings {
  soundEnabled: boolean;
  eyeBreakChimeEnabled: boolean;
  notificationsEnabled: boolean;
  customConfig: TimerConfig;
}

export interface BackgroundCapabilities {
  platform: string;
  supportsExactAlarms: boolean;
  exactAlarmGranted: boolean;
  notificationsGranted: boolean;
  batteryOptimizationExempt: boolean | null;
  supportsForegroundService: boolean;
  supportsSystemTray: boolean;
  forceStopCancelsAlarms: boolean;
  maxScheduledEvents: number;
  statusNote: string;
}

interface PendingNotificationAction {
  action: 'pause' | 'resume' | 'skip' | 'reset' | 'open';
  timestampMs: number;
  eventId: string | null;
}

interface FiredTimerEvent {
  event: {
    id: string;
    kind: 'phaseComplete' | 'eyeBreakStart' | 'eyeBreakEnd' | 'sessionComplete';
    triggerAtMs: number;
    phase: string;
  };
  firedAtMs: number;
  revision: number;
}

export interface PersistedHistoryItem {
  id: string;
  kind: CompletedTimerEvent['kind'];
  startedAtMs: number;
  completedAtMs: number;
  presetId: PresetId;
}

const DEFAULT_SETTINGS: AppSettings = {
  soundEnabled: true,
  eyeBreakChimeEnabled: true,
  notificationsEnabled: true,
  customConfig: { ...TIMER_PRESETS.work },
};

const FALLBACK_CAPABILITIES: BackgroundCapabilities = {
  platform: isTauri() ? 'desktop' : 'web',
  supportsExactAlarms: false,
  exactAlarmGranted: false,
  notificationsGranted: typeof Notification !== 'undefined' ? Notification.permission === 'granted' : false,
  batteryOptimizationExempt: null,
  supportsForegroundService: false,
  supportsSystemTray: false,
  forceStopCancelsAlarms: false,
  maxScheduledEvents: 60,
  statusNote: isTauri()
    ? 'Native background scheduler is active.'
    : 'Browser preview mode: wall-clock reconciliation is active when reopened; install the native app for background alarms.',
};

function phaseLabel(phase: TimerPhase): string {
  if (phase === 'focus') return 'Focus';
  if (phase === 'shortBreak') return 'Short Break';
  if (phase === 'longBreak') return 'Long Break';
  return 'Session Complete';
}

function mapScheduledEvent(event: ScheduledEvent, snapshot: TimerSnapshot, sound: boolean) {
  const cycleIndex = Math.min(snapshot.completedFocusSessions + 1, snapshot.config.focusSessions);
  const totalCycles = snapshot.config.focusSessions;
  switch (event.kind) {
    case 'focusEnd':
      return {
        id: event.id,
        kind: 'phaseComplete' as const,
        triggerAtMs: event.atMs,
        title: 'Focus session complete',
        body: `Cycle ${cycleIndex} of ${totalCycles} finished. Time for a break.`,
        sound,
        phase: 'focus',
        cycleIndex,
      };
    case 'shortBreakEnd':
      return {
        id: event.id,
        kind: 'phaseComplete' as const,
        triggerAtMs: event.atMs,
        title: 'Short break complete',
        body: 'Ready to start the next focus block.',
        sound,
        phase: 'shortBreak',
        cycleIndex,
      };
    case 'longBreakEnd':
      return {
        id: event.id,
        kind: 'phaseComplete' as const,
        triggerAtMs: event.atMs,
        title: 'Long break complete',
        body: 'Refreshed and ready for the next focus block.',
        sound,
        phase: 'longBreak',
        cycleIndex,
      };
    case 'sessionComplete':
      return {
        id: event.id,
        kind: 'sessionComplete' as const,
        triggerAtMs: event.atMs,
        title: 'Pomodoro session complete',
        body: `All ${totalCycles} focus sessions completed!`,
        sound,
        phase: 'complete',
        cycleIndex: totalCycles,
      };
    case 'eyeBreakStart':
      return {
        id: event.id,
        kind: 'eyeBreakStart' as const,
        triggerAtMs: event.atMs,
        title: '20-20-20 Eye Break',
        body: 'Look at something 20 feet away for 20 seconds.',
        sound,
        phase: 'focus',
        cycleIndex,
      };
    case 'eyeBreakEnd':
      return {
        id: event.id,
        kind: 'eyeBreakEnd' as const,
        triggerAtMs: event.atMs,
        title: 'Eye break complete',
        body: 'You can return your gaze to the screen.',
        sound,
        phase: 'focus',
        cycleIndex,
      };
  }
}

function getPhaseDurationMs(snapshot: TimerSnapshot): number {
  if (snapshot.phase === 'focus') return snapshot.config.focusDurationMs;
  if (snapshot.phase === 'shortBreak') return snapshot.config.shortBreakDurationMs;
  if (snapshot.phase === 'longBreak') return snapshot.config.longBreakDurationMs;
  return 0;
}

function parseSettings(raw: SettingsRecord): AppSettings {
  const customRaw = raw.customConfig as Partial<TimerConfig> | undefined;
  const customConfig: TimerConfig = {
    focusDurationMs: typeof customRaw?.focusDurationMs === 'number' ? customRaw.focusDurationMs : DEFAULT_SETTINGS.customConfig.focusDurationMs,
    shortBreakDurationMs: typeof customRaw?.shortBreakDurationMs === 'number' ? customRaw.shortBreakDurationMs : DEFAULT_SETTINGS.customConfig.shortBreakDurationMs,
    longBreakDurationMs: typeof customRaw?.longBreakDurationMs === 'number' ? customRaw.longBreakDurationMs : DEFAULT_SETTINGS.customConfig.longBreakDurationMs,
    longBreakEvery: typeof customRaw?.longBreakEvery === 'number' ? customRaw.longBreakEvery : DEFAULT_SETTINGS.customConfig.longBreakEvery,
    focusSessions: typeof customRaw?.focusSessions === 'number' ? customRaw.focusSessions : DEFAULT_SETTINGS.customConfig.focusSessions,
    autoAdvance: typeof customRaw?.autoAdvance === 'boolean' ? customRaw.autoAdvance : DEFAULT_SETTINGS.customConfig.autoAdvance,
    eyeBreakEnabled: typeof customRaw?.eyeBreakEnabled === 'boolean' ? customRaw.eyeBreakEnabled : DEFAULT_SETTINGS.customConfig.eyeBreakEnabled,
    eyeBreakIntervalMs: typeof customRaw?.eyeBreakIntervalMs === 'number' ? customRaw.eyeBreakIntervalMs : DEFAULT_SETTINGS.customConfig.eyeBreakIntervalMs,
    eyeBreakDurationMs: typeof customRaw?.eyeBreakDurationMs === 'number' ? customRaw.eyeBreakDurationMs : DEFAULT_SETTINGS.customConfig.eyeBreakDurationMs,
  };
  return {
    soundEnabled: typeof raw.soundEnabled === 'boolean' ? raw.soundEnabled : DEFAULT_SETTINGS.soundEnabled,
    eyeBreakChimeEnabled: typeof raw.eyeBreakChimeEnabled === 'boolean' ? raw.eyeBreakChimeEnabled : DEFAULT_SETTINGS.eyeBreakChimeEnabled,
    notificationsEnabled: typeof raw.notificationsEnabled === 'boolean' ? raw.notificationsEnabled : DEFAULT_SETTINGS.notificationsEnabled,
    customConfig,
  };
}

function toSettingsRecord(settings: AppSettings): SettingsRecord {
  return {
    soundEnabled: settings.soundEnabled,
    eyeBreakChimeEnabled: settings.eyeBreakChimeEnabled,
    notificationsEnabled: settings.notificationsEnabled,
    customConfig: { ...settings.customConfig } as unknown as JsonObject,
  };
}

function isTimerSnapshot(value: StorageSnapshot | null): value is StorageSnapshot & TimerSnapshot {
  if (!value) return false;
  return value.schemaVersion === 1 && typeof value.phase === 'string' && typeof value.status === 'string' && typeof value.config === 'object' && value.config !== null;
}

function parseHistoryEntries(entries: HistoryEntry[]): PersistedHistoryItem[] {
  const result: PersistedHistoryItem[] = [];
  for (const entry of entries) {
    if (
      typeof entry.kind === 'string' &&
      typeof entry.startedAtMs === 'number' &&
      typeof entry.completedAtMs === 'number'
    ) {
      const presetId = (entry.presetId === 'work' || entry.presetId === 'study' || entry.presetId === 'custom')
        ? entry.presetId
        : 'work';
      result.push({
        id: typeof entry.id === 'string' ? entry.id : `${entry.kind}:${entry.startedAtMs}:${entry.completedAtMs}`,
        kind: entry.kind as CompletedTimerEvent['kind'],
        startedAtMs: entry.startedAtMs,
        completedAtMs: entry.completedAtMs,
        presetId,
      });
    }
  }
  return result.sort((a, b) => b.completedAtMs - a.completedAtMs);
}

export function useBackgroundTimer() {
  const [snapshot, setSnapshot] = useState<TimerSnapshot>(() => createTimerSnapshot('work'));
  const [settings, setSettings] = useState<AppSettings>(DEFAULT_SETTINGS);
  const [history, setHistory] = useState<PersistedHistoryItem[]>([]);
  const [capabilities, setCapabilities] = useState<BackgroundCapabilities>(FALLBACK_CAPABILITIES);
  const [nowMs, setNowMs] = useState<number>(() => Date.now());
  const [resumeNotice, setResumeNotice] = useState<string | null>(null);
  const [isLoaded, setIsLoaded] = useState(false);

  const snapshotRef = useRef<TimerSnapshot>(snapshot);
  const settingsRef = useRef<AppSettings>(settings);
  const persistedRevisionRef = useRef<number | null>(null);
  const syncedLogCountRef = useRef<number>(0);

  useEffect(() => {
    snapshotRef.current = snapshot;
  }, [snapshot]);

  useEffect(() => {
    settingsRef.current = settings;
  }, [settings]);

  const playChimeForEvent = useCallback((kind: ChimeKind) => {
    const cur = settingsRef.current;
    if (!cur.soundEnabled) return;
    if ((kind === 'eyeBreakStart' || kind === 'eyeBreakEnd') && !cur.eyeBreakChimeEnabled) return;
    chimeEngine.play(kind);
  }, []);

  const syncNativeSchedule = useCallback(async (snap: TimerSnapshot, cfg: AppSettings) => {
    if (!isTauri()) return;
    try {
      if (snap.status === 'idle' || snap.status === 'completed' || snap.phase === 'complete') {
        await invoke('plugin:background-timer|cancel_schedule');
        return;
      }
      const now = Date.now();
      const events = snap.status === 'running'
        ? buildScheduledEvents(snap, now, 60).map((ev) => mapScheduledEvent(ev, snap, cfg.soundEnabled))
        : [];
      const phaseEndsAtMs = snap.status === 'running' && snap.phaseStartedAtMs !== null
        ? snap.phaseStartedAtMs + getPhaseDurationMs(snap)
        : null;
      await invoke('plugin:background-timer|sync_schedule', {
        payload: {
          events,
          state: {
            isRunning: snap.status === 'running',
            isPaused: snap.status === 'paused',
            phase: snap.phase,
            phaseLabel: phaseLabel(snap.phase),
            phaseEndsAtMs,
            pausedRemainingMs: snap.pausedRemainingMs,
            eyeBreakActive: snap.activeEyeBreakEndsAtMs !== null,
            eyeBreakEndsAtMs: snap.activeEyeBreakEndsAtMs,
            cycleIndex: Math.min(snap.completedFocusSessions + 1, snap.config.focusSessions),
            totalCycles: snap.config.focusSessions,
            revision: snap.revision,
          },
          soundEnabled: cfg.soundEnabled,
          notificationsEnabled: cfg.notificationsEnabled,
        },
      });
    } catch {
      // Non-fatal in browser/headless or when plugin is unavailable
    }
  }, []);

  const flushCompletedLog = useCallback(async (snap: TimerSnapshot) => {
    const total = snap.completedPhasesLog.length;
    if (total <= syncedLogCountRef.current) return;
    const newItems = snap.completedPhasesLog.slice(syncedLogCountRef.current);
    syncedLogCountRef.current = total;
    const entries: HistoryEntry[] = newItems.map((item) => ({
      id: `${item.kind}:${item.startedAtMs}:${item.completedAtMs}`,
      kind: item.kind,
      startedAtMs: item.startedAtMs,
      completedAtMs: item.completedAtMs,
      presetId: snap.presetId,
    }));
    try {
      const updated = await storage.appendHistory(entries);
      setHistory(parseHistoryEntries(updated));
    } catch {
      // Keep in-memory state intact
    }
  }, []);

  const commitSnapshot = useCallback(
    async (next: TimerSnapshot, options: { syncNative?: boolean } = {}) => {
      const expected = persistedRevisionRef.current;
      const normalized: TimerSnapshot = {
        ...next,
        revision: (expected ?? -1) + 1,
      };
      snapshotRef.current = normalized;
      setSnapshot(normalized);
      setNowMs(Date.now());
      try {
        const saved = await storage.saveSnapshot(normalized as unknown as StorageSnapshot, expected);
        persistedRevisionRef.current = saved.revision;
      } catch {
        // Fallback if revision drifted
        try {
          const latest = await storage.getSnapshot();
          const latestRev = latest?.revision ?? null;
          const retried: TimerSnapshot = { ...normalized, revision: (latestRev ?? -1) + 1 };
          const saved = await storage.saveSnapshot(retried as unknown as StorageSnapshot, latestRev);
          persistedRevisionRef.current = saved.revision;
          snapshotRef.current = retried;
          setSnapshot(retried);
        } catch {
          // Ignore storage failure in degraded mode
        }
      }
      await flushCompletedLog(normalized);
      if (options.syncNative !== false) {
        await syncNativeSchedule(normalized, settingsRef.current);
      }
    },
    [flushCompletedLog, syncNativeSchedule],
  );

  const refreshCapabilities = useCallback(async () => {
    if (!isTauri()) {
      setCapabilities({
        ...FALLBACK_CAPABILITIES,
        notificationsGranted: typeof Notification !== 'undefined' ? Notification.permission === 'granted' : false,
      });
      return;
    }
    try {
      const caps = await invoke<BackgroundCapabilities>('plugin:background-timer|get_capabilities');
      setCapabilities(caps);
    } catch {
      // Keep existing capabilities
    }
  }, []);

  const requestBackgroundPermissions = useCallback(async () => {
    if (!isTauri()) {
      if (typeof Notification !== 'undefined' && Notification.permission === 'default') {
        await Notification.requestPermission().catch(() => undefined);
      }
      await refreshCapabilities();
      return;
    }
    try {
      const res = await invoke<{ capabilities: BackgroundCapabilities }>('plugin:background-timer|request_permissions');
      setCapabilities(res.capabilities);
    } catch {
      await refreshCapabilities();
    }
  }, [refreshCapabilities]);

  const applyPendingActions = useCallback(
    async (baseSnapshot: TimerSnapshot): Promise<TimerSnapshot> => {
      if (!isTauri()) return baseSnapshot;
      try {
        const res = await invoke<{ actions: PendingNotificationAction[] }>('plugin:background-timer|consume_pending_actions');
        if (!res.actions || res.actions.length === 0) return baseSnapshot;
        let current = baseSnapshot;
        for (const item of res.actions) {
          const at = item.timestampMs || Date.now();
          current = reconcile(current, at);
          if (item.action === 'pause') current = pause(current, at);
          else if (item.action === 'resume') current = resume(current, at);
          else if (item.action === 'skip') current = skip(current, at);
          else if (item.action === 'reset') current = reset(current, at);
        }
        return current;
      } catch {
        return baseSnapshot;
      }
    },
    [],
  );

  const reconcileAndSync = useCallback(
    async (source: 'init' | 'resume' | 'tick' | 'event') => {
      const now = Date.now();
      let current = snapshotRef.current;
      const beforeStatus = current.status;
      const beforePhase = current.phase;
      const beforeEye = current.activeEyeBreakEndsAtMs;
      const beforeLogLen = current.completedPhasesLog.length;

      current = await applyPendingActions(current);
      const reconciled = reconcile(current, now);
      setNowMs(now);

      if (reconciled !== snapshotRef.current) {
        await commitSnapshot(reconciled);
        const newLogCount = reconciled.completedPhasesLog.length - beforeLogLen;
        if (source === 'resume' && newLogCount > 0) {
          setResumeNotice(
            `Reconciled ${newLogCount} phase transition${newLogCount > 1 ? 's' : ''} using wall-clock time while away.`,
          );
        }
        if (source === 'tick' || source === 'event') {
          if (reconciled.status === 'completed' && beforeStatus !== 'completed') {
            playChimeForEvent('sessionComplete');
          } else if (reconciled.phase !== beforePhase) {
            playChimeForEvent(beforePhase === 'focus' ? 'focusEnd' : 'breakEnd');
          } else if (reconciled.activeEyeBreakEndsAtMs !== null && beforeEye === null) {
            playChimeForEvent('eyeBreakStart');
          } else if (reconciled.activeEyeBreakEndsAtMs === null && beforeEye !== null) {
            playChimeForEvent('eyeBreakEnd');
          }
        }
      }
    },
    [applyPendingActions, commitSnapshot, playChimeForEvent],
  );

  // Initial load from Tier 1 storage + wall-clock reconciliation
  useEffect(() => {
    let active = true;
    const bootstrap = async () => {
      try {
        const [rawSnap, rawSettings, rawHistory] = await Promise.all([
          storage.getSnapshot(),
          storage.getSettings(),
          storage.getHistory(),
        ]);
        if (!active) return;

        const parsedSettings = parseSettings(rawSettings);
        settingsRef.current = parsedSettings;
        setSettings(parsedSettings);
        setHistory(parseHistoryEntries(rawHistory));

        if (isTimerSnapshot(rawSnap)) {
          persistedRevisionRef.current = rawSnap.revision;
          syncedLogCountRef.current = rawSnap.completedPhasesLog.length;
          const now = Date.now();
          let updated = await applyPendingActions(rawSnap);
          const beforePhase = updated.phase;
          const beforeLog = updated.completedPhasesLog.length;
          updated = reconcile(updated, now);
          if (updated !== rawSnap) {
            await commitSnapshot(updated);
            const diff = updated.completedPhasesLog.length - beforeLog;
            if (diff > 0 || updated.phase !== beforePhase) {
              setResumeNotice(
                'Timer synced with real elapsed wall-clock time since your last session.',
              );
            }
          } else {
            snapshotRef.current = updated;
            setSnapshot(updated);
            await syncNativeSchedule(updated, parsedSettings);
          }
        } else {
          const initial = createTimerSnapshot('work');
          snapshotRef.current = initial;
          setSnapshot(initial);
        }
        await refreshCapabilities();
      } finally {
        if (active) setIsLoaded(true);
      }
    };
    void bootstrap();
    return () => {
      active = false;
    };
  }, [applyPendingActions, commitSnapshot, refreshCapabilities, syncNativeSchedule]);

  // Foreground 250ms tick for smooth countdown and boundary detection
  useEffect(() => {
    if (!isLoaded) return;
    const timer = window.setInterval(() => {
      const now = Date.now();
      setNowMs(now);
      const cur = snapshotRef.current;
      if (cur.status !== 'running') return;
      const remaining = getRemainingMs(cur, now);
      const eyeDue =
        cur.phase === 'focus' &&
        cur.config.eyeBreakEnabled &&
        cur.eyeBreakAnchorMs !== null &&
        cur.activeEyeBreakEndsAtMs === null &&
        now >= cur.eyeBreakAnchorMs + cur.config.eyeBreakIntervalMs;
      const eyeEnded = cur.activeEyeBreakEndsAtMs !== null && now >= cur.activeEyeBreakEndsAtMs;
      if (remaining <= 0 || eyeDue || eyeEnded) {
        void reconcileAndSync('tick');
      }
    }, 250);
    return () => window.clearInterval(timer);
  }, [isLoaded, reconcileAndSync]);

  // Reconcile on visibility/focus/resume + Tauri native events
  useEffect(() => {
    if (!isLoaded) return;
    const onWake = () => {
      if (document.visibilityState === 'visible') {
        void reconcileAndSync('resume');
        void refreshCapabilities();
      }
    };
    document.addEventListener('visibilitychange', onWake);
    window.addEventListener('focus', onWake);
    window.addEventListener('pageshow', onWake);

    let unlistenFocus: (() => void) | null = null;
    let unlistenFired: (() => void) | null = null;
    if (isTauri()) {
      void listen('tauri://focus', () => {
        void reconcileAndSync('resume');
      }).then((fn) => {
        unlistenFocus = fn;
      });
      void listen<FiredTimerEvent>('background-timer://event-fired', () => {
        void reconcileAndSync('event');
      }).then((fn) => {
        unlistenFired = fn;
      });
    }
    return () => {
      document.removeEventListener('visibilitychange', onWake);
      window.removeEventListener('focus', onWake);
      window.removeEventListener('pageshow', onWake);
      unlistenFocus?.();
      unlistenFired?.();
    };
  }, [isLoaded, reconcileAndSync, refreshCapabilities]);

  const startTimer = useCallback(() => {
    chimeEngine.unlock();
    setResumeNotice(null);
    const next = start(snapshotRef.current, Date.now());
    void commitSnapshot(next);
  }, [commitSnapshot]);

  const pauseTimer = useCallback(() => {
    const next = pause(snapshotRef.current, Date.now());
    void commitSnapshot(next);
  }, [commitSnapshot]);

  const resumeTimer = useCallback(() => {
    chimeEngine.unlock();
    const next = resume(snapshotRef.current, Date.now());
    void commitSnapshot(next);
  }, [commitSnapshot]);

  const resetTimer = useCallback(() => {
    setResumeNotice(null);
    const next = reset(snapshotRef.current, Date.now());
    void commitSnapshot(next);
  }, [commitSnapshot]);

  const skipPhase = useCallback(() => {
    chimeEngine.unlock();
    const next = skip(snapshotRef.current, Date.now());
    void commitSnapshot(next);
  }, [commitSnapshot]);

  const dismissEyeBreak = useCallback(() => {
    const next = acknowledgeEyeBreak(snapshotRef.current, Date.now());
    void commitSnapshot(next);
  }, [commitSnapshot]);

  const selectPreset = useCallback(
    (presetId: PresetId) => {
      setResumeNotice(null);
      const next =
        presetId === 'custom'
          ? createCustomTimerSnapshot(settingsRef.current.customConfig)
          : createTimerSnapshot(presetId);
      syncedLogCountRef.current = 0;
      void commitSnapshot(next);
    },
    [commitSnapshot],
  );

  const updateCustomConfig = useCallback(
    (config: TimerConfig) => {
      const nextSettings: AppSettings = { ...settingsRef.current, customConfig: config };
      settingsRef.current = nextSettings;
      setSettings(nextSettings);
      void storage.saveSettings(toSettingsRecord(nextSettings));
      if (snapshotRef.current.presetId === 'custom' && snapshotRef.current.status === 'idle') {
        const nextSnap = createCustomTimerSnapshot(config);
        void commitSnapshot(nextSnap);
      }
    },
    [commitSnapshot],
  );

  const updateAppSettings = useCallback(
    (patch: Partial<AppSettings>) => {
      const nextSettings: AppSettings = { ...settingsRef.current, ...patch };
      settingsRef.current = nextSettings;
      setSettings(nextSettings);
      void storage.saveSettings(toSettingsRecord(nextSettings));
      void syncNativeSchedule(snapshotRef.current, nextSettings);
    },
    [syncNativeSchedule],
  );

  const reloadFromStorage = useCallback(async () => {
    const [rawSnap, rawSettings, rawHistory] = await Promise.all([
      storage.getSnapshot(),
      storage.getSettings(),
      storage.getHistory(),
    ]);
    const parsedSettings = parseSettings(rawSettings);
    settingsRef.current = parsedSettings;
    setSettings(parsedSettings);
    setHistory(parseHistoryEntries(rawHistory));
    if (isTimerSnapshot(rawSnap)) {
      persistedRevisionRef.current = rawSnap.revision;
      syncedLogCountRef.current = rawSnap.completedPhasesLog.length;
      const reconciled = reconcile(rawSnap, Date.now());
      snapshotRef.current = reconciled;
      setSnapshot(reconciled);
      await syncNativeSchedule(reconciled, parsedSettings);
    }
  }, [syncNativeSchedule]);

  const clearHistory = useCallback(async () => {
    await storage.replaceHistory([]);
    setHistory([]);
  }, []);

  const remainingMs = useMemo(() => getRemainingMs(snapshot, nowMs), [snapshot, nowMs]);
  const totalPhaseMs = useMemo(() => getPhaseDurationMs(snapshot), [snapshot]);

  const eyeBreakRemainingMs = useMemo(() => {
    if (snapshot.activeEyeBreakEndsAtMs !== null) {
      return Math.max(0, snapshot.activeEyeBreakEndsAtMs - nowMs);
    }
    if (snapshot.eyeBreakPausedRemainingMs !== null) {
      return Math.max(0, snapshot.eyeBreakPausedRemainingMs);
    }
    return 0;
  }, [snapshot.activeEyeBreakEndsAtMs, snapshot.eyeBreakPausedRemainingMs, nowMs]);

  const isEyeBreakActive =
    snapshot.status !== 'idle' &&
    snapshot.status !== 'completed' &&
    (snapshot.activeEyeBreakEndsAtMs !== null || snapshot.eyeBreakPausedRemainingMs !== null) &&
    eyeBreakRemainingMs > 0;

  const nextEyeBreakInMs = useMemo(() => {
    if (
      snapshot.phase !== 'focus' ||
      !snapshot.config.eyeBreakEnabled ||
      snapshot.status === 'idle' ||
      snapshot.status === 'completed' ||
      isEyeBreakActive
    ) {
      return null;
    }
    if (snapshot.status === 'paused') {
      const elapsed = snapshot.eyeBreakPausedIntervalElapsedMs ?? 0;
      return Math.max(0, snapshot.config.eyeBreakIntervalMs - elapsed);
    }
    if (snapshot.eyeBreakAnchorMs === null) return null;
    const elapsedSinceAnchor = Math.max(0, nowMs - snapshot.eyeBreakAnchorMs);
    const mod = elapsedSinceAnchor % snapshot.config.eyeBreakIntervalMs;
    return snapshot.config.eyeBreakIntervalMs - mod;
  }, [snapshot, isEyeBreakActive, nowMs]);

  return {
    isLoaded,
    snapshot,
    settings,
    history,
    capabilities,
    remainingMs,
    totalPhaseMs,
    isEyeBreakActive,
    eyeBreakRemainingMs,
    nextEyeBreakInMs,
    resumeNotice,
    dismissResumeNotice: () => setResumeNotice(null),
    startTimer,
    pauseTimer,
    resumeTimer,
    resetTimer,
    skipPhase,
    dismissEyeBreak,
    selectPreset,
    updateCustomConfig,
    updateAppSettings,
    requestBackgroundPermissions,
    refreshCapabilities,
    reloadFromStorage,
    clearHistory,
  };
}
