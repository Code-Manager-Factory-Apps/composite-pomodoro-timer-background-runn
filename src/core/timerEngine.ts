import { createCustomTimerSnapshot, createTimerSnapshot, TIMER_PRESETS } from "./presets.ts";
import type { CompletedTimerEvent, TimerPhase, TimerSnapshot } from "./types.ts";

const bump = (snapshot: TimerSnapshot): TimerSnapshot => ({ ...snapshot, revision: snapshot.revision + 1 });
const phaseDuration = (snapshot: TimerSnapshot, phase = snapshot.phase): number => {
  if (phase === "focus") return snapshot.config.focusDurationMs;
  if (phase === "shortBreak") return snapshot.config.shortBreakDurationMs;
  if (phase === "longBreak") return snapshot.config.longBreakDurationMs;
  return 0;
};

/** Computes exact milliseconds remaining from the snapshot and current wall clock. */
export function getRemainingMs(snapshot: TimerSnapshot, nowMs: number): number {
  if (snapshot.status === "completed" || snapshot.phase === "complete") return 0;
  if (snapshot.status !== "running" || snapshot.phaseStartedAtMs === null) {
    return Math.max(0, snapshot.pausedRemainingMs ?? phaseDuration(snapshot));
  }
  return Math.max(0, snapshot.phaseStartedAtMs + phaseDuration(snapshot) - nowMs);
}

function beginPhase(snapshot: TimerSnapshot, phase: TimerPhase, atMs: number): TimerSnapshot {
  if (phase === "complete") {
    return {
      ...snapshot, phase, status: "completed", phaseStartedAtMs: null, pausedRemainingMs: 0,
      eyeBreakAnchorMs: null, activeEyeBreakEndsAtMs: null,
      eyeBreakPausedRemainingMs: null, eyeBreakPausedIntervalElapsedMs: null,
    };
  }
  const isFocus = phase === "focus";
  return {
    ...snapshot, phase, status: "running", phaseStartedAtMs: atMs,
    pausedRemainingMs: null,
    eyeBreakAnchorMs: isFocus && snapshot.config.eyeBreakEnabled ? atMs : null,
    eyeBreakPausedRemainingMs: null,
    eyeBreakPausedIntervalElapsedMs: null,
  };
}

function nextPhase(snapshot: TimerSnapshot): TimerPhase {
  if (snapshot.phase === "focus") {
    // Callers increment completedFocusSessions before asking for the next phase.
    const completed = snapshot.completedFocusSessions;
    if (completed % snapshot.config.longBreakEvery === 0) return "longBreak";
    if (completed >= snapshot.config.focusSessions) return "complete";
    return "shortBreak";
  }
  if (snapshot.phase === "shortBreak" || snapshot.phase === "longBreak") {
    return snapshot.completedFocusSessions >= snapshot.config.focusSessions ? "complete" : "focus";
  }
  return "complete";
}

function appendLog(snapshot: TimerSnapshot, event: CompletedTimerEvent): TimerSnapshot {
  return { ...snapshot, completedPhasesLog: [...snapshot.completedPhasesLog, event] };
}

/** Starts an idle timer. A paused timer should use resume(). */
export function start(snapshot: TimerSnapshot, nowMs: number): TimerSnapshot {
  if (snapshot.status === "running" || snapshot.status === "completed") return snapshot;
  const remaining = snapshot.pausedRemainingMs ?? phaseDuration(snapshot);
  const next = {
    ...snapshot,
    status: "running" as const,
    phaseStartedAtMs: nowMs - (phaseDuration(snapshot) - remaining),
    pausedRemainingMs: null,
    eyeBreakAnchorMs: snapshot.phase === "focus" && snapshot.config.eyeBreakEnabled
      ? nowMs - (snapshot.eyeBreakPausedIntervalElapsedMs ?? 0)
      : null,
    activeEyeBreakEndsAtMs: snapshot.eyeBreakPausedRemainingMs === null
      ? snapshot.activeEyeBreakEndsAtMs
      : nowMs + snapshot.eyeBreakPausedRemainingMs,
    eyeBreakPausedRemainingMs: null,
    eyeBreakPausedIntervalElapsedMs: null,
  };
  return bump(next);
}

export function pause(snapshot: TimerSnapshot, nowMs: number): TimerSnapshot {
  if (snapshot.status !== "running" || snapshot.phaseStartedAtMs === null) return snapshot;
  const eyeElapsed = snapshot.eyeBreakAnchorMs === null
    ? null
    : Math.max(0, nowMs - snapshot.eyeBreakAnchorMs) % snapshot.config.eyeBreakIntervalMs;
  return bump({
    ...snapshot,
    status: "paused",
    pausedRemainingMs: Math.max(0, snapshot.phaseStartedAtMs + phaseDuration(snapshot) - nowMs),
    phaseStartedAtMs: null,
    eyeBreakPausedRemainingMs: snapshot.activeEyeBreakEndsAtMs === null
      ? null : Math.max(0, snapshot.activeEyeBreakEndsAtMs - nowMs),
    eyeBreakPausedIntervalElapsedMs: eyeElapsed,
    activeEyeBreakEndsAtMs: null,
  });
}

export function resume(snapshot: TimerSnapshot, nowMs: number): TimerSnapshot {
  return snapshot.status === "paused" ? start(snapshot, nowMs) : snapshot;
}

export function reset(snapshot: TimerSnapshot, nowMs = 0): TimerSnapshot {
  const fresh = snapshot.presetId === "custom"
    ? createCustomTimerSnapshot(snapshot.config)
    : createTimerSnapshot(snapshot.presetId, snapshot.config === TIMER_PRESETS[snapshot.presetId] ? {} : snapshot.config);
  return { ...fresh, revision: snapshot.revision + 1, acknowledgedEyeBreakAtMs: nowMs };
}

/** Advances to the next configured phase immediately. */
export function skip(snapshot: TimerSnapshot, nowMs: number): TimerSnapshot {
  if (snapshot.status === "completed" || snapshot.phase === "complete") return snapshot;
  let updated = snapshot;
  if (snapshot.phase === "focus") updated = { ...updated, completedFocusSessions: updated.completedFocusSessions + 1 };
  if (snapshot.status === "running" && snapshot.phaseStartedAtMs !== null) {
    updated = appendLog(updated, {
      kind: snapshot.phase as CompletedTimerEvent["kind"],
      startedAtMs: snapshot.phaseStartedAtMs,
      completedAtMs: nowMs,
    });
  }
  const phase = nextPhase(updated);
  return bump(beginPhase(updated, phase, nowMs));
}

/** Acknowledge/dismiss an in-progress 20 second eye break. */
export function acknowledgeEyeBreak(snapshot: TimerSnapshot, nowMs: number): TimerSnapshot {
  if (snapshot.activeEyeBreakEndsAtMs === null && snapshot.eyeBreakPausedRemainingMs === null) return snapshot;
  const endsAtMs = snapshot.activeEyeBreakEndsAtMs ?? nowMs + (snapshot.eyeBreakPausedRemainingMs ?? 0);
  const updated = appendLog(snapshot, {
    kind: "eyeBreak",
    startedAtMs: endsAtMs - snapshot.config.eyeBreakDurationMs,
    completedAtMs: nowMs,
  });
  return bump({
    ...updated,
    activeEyeBreakEndsAtMs: null,
    eyeBreakPausedRemainingMs: null,
    acknowledgedEyeBreakAtMs: nowMs,
  });
}

function processEyeEvents(snapshot: TimerSnapshot, untilMs: number): TimerSnapshot {
  let result = snapshot;
  let nextStart = result.phase === "focus" && result.eyeBreakAnchorMs !== null && result.config.eyeBreakEnabled
    ? result.eyeBreakAnchorMs + result.config.eyeBreakIntervalMs : Number.POSITIVE_INFINITY;
  while (true) {
    const activeEnd = result.activeEyeBreakEndsAtMs ?? Number.POSITIVE_INFINITY;
    const eventAt = Math.min(nextStart, activeEnd);
    if (eventAt > untilMs) break;
    if (activeEnd <= nextStart) {
      result = appendLog({ ...result, activeEyeBreakEndsAtMs: null }, {
        kind: "eyeBreak", startedAtMs: activeEnd - result.config.eyeBreakDurationMs, completedAtMs: activeEnd,
      });
    } else {
      const end = nextStart + result.config.eyeBreakDurationMs;
      result = { ...result, activeEyeBreakEndsAtMs: end };
      nextStart += result.config.eyeBreakIntervalMs;
    }
  }
  return result;
}

/**
 * Reconciles persisted state against wall time. It can cross any number of
 * focus/break boundaries, including after process death or device reboot.
 */
export function reconcile(snapshot: TimerSnapshot, nowMs: number): TimerSnapshot {
  if (snapshot.status !== "running" || snapshot.phaseStartedAtMs === null) return snapshot;
  let result = snapshot;
  let changed = false;
  let safety = 0;
  while (result.status === "running" && result.phaseStartedAtMs !== null && safety++ < 10_000) {
    const boundary = result.phaseStartedAtMs + phaseDuration(result);
    if (boundary > nowMs) {
      result = processEyeEvents(result, nowMs);
      break;
    }
    result = processEyeEvents(result, boundary);
    if (!result.config.autoAdvance) {
      result = pause(result, boundary);
      result = { ...result, pausedRemainingMs: 0 };
      changed = true;
      break;
    }
    const phase = result.phase;
    const phaseStartedAtMs = result.phaseStartedAtMs;
    if (phase === "focus") result = { ...result, completedFocusSessions: result.completedFocusSessions + 1 };
    result = appendLog(result, { kind: phase as CompletedTimerEvent["kind"], startedAtMs: phaseStartedAtMs ?? boundary, completedAtMs: boundary });
    const followingPhase = nextPhase(result);
    result = bump(beginPhase(result, followingPhase, boundary));
    changed = true;
  }
  if (result !== snapshot && !changed) return bump(result);
  return result;
}
