/** Timer state is persisted as epoch milliseconds so it survives suspension and reboot. */
export type TimerPhase = "focus" | "shortBreak" | "longBreak" | "complete";
export type TimerStatus = "idle" | "running" | "paused" | "completed";
export type PresetId = "work" | "study" | "custom";

export interface TimerConfig {
  focusDurationMs: number;
  shortBreakDurationMs: number;
  longBreakDurationMs: number;
  longBreakEvery: number;
  focusSessions: number;
  autoAdvance: boolean;
  eyeBreakEnabled: boolean;
  eyeBreakIntervalMs: number;
  eyeBreakDurationMs: number;
}

export interface CompletedTimerEvent {
  kind: "focus" | "shortBreak" | "longBreak" | "eyeBreak";
  startedAtMs: number;
  completedAtMs: number;
}

/**
 * Authoritative persisted state. `phaseStartedAtMs` is the wall-clock phase
 * start while running; `pausedRemainingMs` is the frozen duration while paused.
 * The eye-break clock runs alongside focus and is frozen independently on pause.
 */
export interface TimerSnapshot {
  schemaVersion: 1;
  revision: number;
  presetId: PresetId;
  config: TimerConfig;
  status: TimerStatus;
  phase: TimerPhase;
  phaseStartedAtMs: number | null;
  pausedRemainingMs: number | null;
  completedFocusSessions: number;
  completedPhasesLog: CompletedTimerEvent[];
  eyeBreakAnchorMs: number | null;
  activeEyeBreakEndsAtMs: number | null;
  eyeBreakPausedRemainingMs: number | null;
  eyeBreakPausedIntervalElapsedMs: number | null;
  acknowledgedEyeBreakAtMs: number | null;
}

export type ScheduledEventKind =
  | "focusEnd"
  | "shortBreakEnd"
  | "longBreakEnd"
  | "sessionComplete"
  | "eyeBreakStart"
  | "eyeBreakEnd";

export interface ScheduledEvent {
  kind: ScheduledEventKind;
  atMs: number;
  /** Stable deduplication key for native alarm/notification adapters. */
  id: string;
}
