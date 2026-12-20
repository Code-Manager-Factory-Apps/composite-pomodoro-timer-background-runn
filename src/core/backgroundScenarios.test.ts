import { createCustomTimerSnapshot, createTimerSnapshot } from "./presets.ts";
import { buildScheduledEvents } from "./schedulePlanner.ts";
import { getRemainingMs, pause, reconcile, reset, resume, start } from "./timerEngine.ts";
import type { TimerConfig, TimerSnapshot } from "./types.ts";

function assert(condition: unknown, message: string): asserts condition {
  if (!condition) throw new Error(`Background scenario failed: ${message}`);
}

const config: TimerConfig = {
  focusDurationMs: 100_000,
  shortBreakDurationMs: 20_000,
  longBreakDurationMs: 40_000,
  longBreakEvery: 2,
  focusSessions: 1,
  autoAdvance: true,
  eyeBreakEnabled: true,
  eyeBreakIntervalMs: 30_000,
  eyeBreakDurationMs: 20_000,
};

function onePhaseSession(): TimerSnapshot {
  return createCustomTimerSnapshot(config);
}

function assertCompletedAfterClose(label: string, elapsedMs: number): void {
  const startedAt = 1_000_000;
  const closedSnapshot = start(onePhaseSession(), startedAt);
  // The persisted snapshot is the only input on reopen; elapsed time is supplied
  // by the wall clock, exactly as it is after process death or device restart.
  const reopened = reconcile(closedSnapshot, startedAt + elapsedMs);
  assert(reopened.status === "completed", `${label} catches up to completed session`);
  assert(reopened.phase === "complete", `${label} exposes the completed phase`);
  assert(reopened.completedPhasesLog.some((entry) => entry.kind === "focus" && entry.completedAtMs === startedAt + config.focusDurationMs), `${label} records the actual phase-end instant`);
  assert(getRemainingMs(reopened, startedAt + elapsedMs) === 0, `${label} reports zero remaining time`);
}

export function runBackgroundScenarioTests(): void {
  // Swipe-away and locked-screen intervals share the same wall-clock contract.
  assertCompletedAfterClose("swipe-away past phase end", config.focusDurationMs + 1);
  assertCompletedAfterClose("screen lock past phase length", config.focusDurationMs + 60_000);

  // A paused snapshot remains frozen no matter how long the app is closed.
  const startedAt = 5_000;
  const pausedAt = startedAt + 12_345;
  const paused = pause(start(onePhaseSession(), startedAt), pausedAt);
  assert(paused.status === "paused", "pause state persists through close");
  assert(paused.pausedRemainingMs === 87_655, "pause stores exact milliseconds remaining");
  const reopenedPaused = reconcile(paused, pausedAt + 8 * 60 * 60_000);
  assert(reopenedPaused.status === "paused", "reopen leaves a paused timer paused");
  assert(getRemainingMs(reopenedPaused, pausedAt + 8 * 60 * 60_000) === 87_655, "reopen preserves exact paused time");
  const resumed = resume(reopenedPaused, pausedAt + 8 * 60 * 60_000);
  assert(getRemainingMs(resumed, pausedAt + 8 * 60 * 60_000) === 87_655, "resume starts from frozen remainder");

  // Reboot recovery uses the same durable UTC timestamp and reconciles every
  // elapsed boundary instead of trusting a process-local interval counter.
  const rebootStart = 1_700_000_000_000;
  const rebootedMidPhase = reconcile(start(onePhaseSession(), rebootStart), rebootStart + 45_678);
  assert(rebootedMidPhase.status === "running" && rebootedMidPhase.phase === "focus", "reboot keeps the still-running focus phase");
  assert(getRemainingMs(rebootedMidPhase, rebootStart + 45_678) === 54_322, "reboot recovery computes real elapsed remainder");
  assertCompletedAfterClose("post-reboot recovery after phase end", config.focusDurationMs + 5_000);

  // Study mode emits eye-rest start and end events independently of phase ends.
  const study = start(createTimerSnapshot("study"), rebootStart);
  const eyeEvents = buildScheduledEvents(study, rebootStart).filter((event) => event.kind.startsWith("eyeBreak"));
  assert(eyeEvents.some((event) => event.kind === "eyeBreakStart" && event.atMs === rebootStart + 20 * 60_000), "20-20-20 first reminder is scheduled while focus runs");
  assert(eyeEvents.some((event) => event.kind === "eyeBreakEnd" && event.atMs === rebootStart + 20 * 60_000 + 20_000), "20-second eye-rest end alert is scheduled");
  assert(eyeEvents.some((event) => event.kind === "eyeBreakStart" && event.atMs === rebootStart + 40 * 60_000), "second reminder is scheduled during the same focus phase");

  // A reset initiated from either surface must invalidate phase/end alarms.
  // The iOS notification action mutates its shared persisted state and clears
  // managed notifications; the app's equivalent reset produces this same state.
  const running = start(onePhaseSession(), rebootStart);
  const beforeReset = buildScheduledEvents(running, rebootStart);
  assert(beforeReset.length > 0, "running timer has pending phase notifications");
  const notificationReset = reset(running, rebootStart + 1);
  assert(notificationReset.status === "idle" && notificationReset.phase === "focus", "notification Stop & Reset returns shared timer state to idle focus");
  assert(buildScheduledEvents(notificationReset, rebootStart + 1).length === 0, "reset state cancels future notification events");
  const appReset = reset(running, rebootStart + 2);
  assert(appReset.status === notificationReset.status && appReset.phase === notificationReset.phase, "in-app reset converges to notification reset state");
  assert(buildScheduledEvents(appReset, rebootStart + 2).length === 0, "in-app reset cancels future events too");
}

runBackgroundScenarioTests();
