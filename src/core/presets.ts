import type { PresetId, TimerConfig, TimerSnapshot } from "./types.ts";

const minute = 60_000;

export const TIMER_PRESETS: Record<Exclude<PresetId, "custom">, TimerConfig> = {
  work: {
    focusDurationMs: 25 * minute,
    shortBreakDurationMs: 5 * minute,
    longBreakDurationMs: 15 * minute,
    longBreakEvery: 4,
    focusSessions: 4,
    autoAdvance: true,
    eyeBreakEnabled: true,
    eyeBreakIntervalMs: 20 * minute,
    eyeBreakDurationMs: 20_000,
  },
  study: {
    focusDurationMs: 50 * minute,
    shortBreakDurationMs: 10 * minute,
    longBreakDurationMs: 30 * minute,
    longBreakEvery: 4,
    focusSessions: 4,
    autoAdvance: true,
    eyeBreakEnabled: true,
    eyeBreakIntervalMs: 20 * minute,
    eyeBreakDurationMs: 20_000,
  },
};

export function createTimerSnapshot(
  presetId: Exclude<PresetId, "custom"> = "work",
  overrides: Partial<TimerConfig> = {},
): TimerSnapshot {
  return {
    schemaVersion: 1,
    revision: 0,
    presetId,
    config: { ...TIMER_PRESETS[presetId], ...overrides },
    status: "idle",
    phase: "focus",
    phaseStartedAtMs: null,
    pausedRemainingMs: TIMER_PRESETS[presetId].focusDurationMs,
    completedFocusSessions: 0,
    completedPhasesLog: [],
    eyeBreakAnchorMs: null,
    activeEyeBreakEndsAtMs: null,
    eyeBreakPausedRemainingMs: null,
    eyeBreakPausedIntervalElapsedMs: null,
    acknowledgedEyeBreakAtMs: null,
  };
}

export function createCustomTimerSnapshot(config: TimerConfig): TimerSnapshot {
  return {
    ...createTimerSnapshot("work"),
    presetId: "custom",
    config: { ...config },
    pausedRemainingMs: config.focusDurationMs,
  };
}
