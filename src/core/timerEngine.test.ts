import { createCustomTimerSnapshot, createTimerSnapshot } from "./presets.ts";
import { acknowledgeEyeBreak, getRemainingMs, pause, reconcile, resume, start } from "./timerEngine.ts";
import { buildScheduledEvents } from "./schedulePlanner.ts";
import type { TimerConfig } from "./types.ts";

function assert(condition: unknown, message: string): asserts condition {
  if (!condition) throw new Error(`Timer engine test failed: ${message}`);
}

const config: TimerConfig = {
  focusDurationMs: 100_000,
  shortBreakDurationMs: 20_000,
  longBreakDurationMs: 40_000,
  longBreakEvery: 2,
  focusSessions: 4,
  autoAdvance: true,
  eyeBreakEnabled: true,
  eyeBreakIntervalMs: 30_000,
  eyeBreakDurationMs: 20_000,
};

export function runTimerEngineTests(): void {
  // Background/locked/closed fast-forward crosses focus, short break, focus, long break.
  let state = start(createCustomTimerSnapshot(config), 1_000);
  state = reconcile(state, 1_000 + 100_000 + 20_000 + 100_000 + 40_000 + 50_000);
  assert(state.phase === "focus" && state.status === "running", "catches up across multiple phase boundaries");
  assert(state.completedFocusSessions === 2, "counts completed focus sessions during catch-up");
  assert(state.completedPhasesLog.filter((entry) => entry.kind === "focus").length === 2, "logs each elapsed focus");

  // 20-20-20 reminders run in parallel during long focus phases.
  const study = start(createTimerSnapshot("study"), 0);
  const horizon = buildScheduledEvents(study, 0);
  assert(horizon.some((event) => event.kind === "eyeBreakStart" && event.atMs === 20 * 60_000), "plans first eye break inside study focus");
  assert(horizon.some((event) => event.kind === "eyeBreakEnd" && event.atMs === 20 * 60_000 + 20_000), "plans eye-break end chime");
  assert(horizon.some((event) => event.kind === "eyeBreakStart" && event.atMs === 40 * 60_000), "plans second eye break inside study focus");

  // Pause, close, and reopen preserve the exact millisecond remainder.
  let paused = pause(start(createCustomTimerSnapshot(config), 123), 12_345);
  assert(paused.pausedRemainingMs === 87_778, "freezes exact remaining milliseconds");
  const reopened = resume(paused, 9_000_000);
  assert(reopened.phaseStartedAtMs === 9_000_000 - (100_000 - 87_778), "resumes from exact remaining milliseconds");
  assert(getRemainingMs(reopened, 9_000_000) === 87_778, "calculates resumed remaining time exactly");

  // Reboot catch-up uses timestamps and computes the remainder from real elapsed time.
  const rebooted = reconcile(start(createCustomTimerSnapshot(config), 10_000), 45_678);
  assert(rebooted.phase === "focus" && rebooted.phaseStartedAtMs === 10_000, "keeps persisted wall-clock start after reboot");
  assert(100_000 - (45_678 - (rebooted.phaseStartedAtMs ?? 0)) === 64_322, "remaining time reflects reboot elapsed time");
  assert(getRemainingMs(rebooted, 45_678) === 64_322, "remaining-time helper reflects wall-clock elapsed time");

  // Reconciliation logs parallel eye events and monotonically advances revisions.
  const before = start(createCustomTimerSnapshot(config), 0);
  const after = reconcile(before, 75_000);
  assert(after.completedPhasesLog.some((entry) => entry.kind === "eyeBreak"), "reconciles eye-break intervals");
  assert(after.revision > before.revision, "revision increases when state changes");
  assert(acknowledgeEyeBreak(after, 75_001).revision > after.revision, "acknowledges active eye break");
  const noActiveBreak = reconcile(before, 85_000);
  assert(acknowledgeEyeBreak(noActiveBreak, 85_001).revision === noActiveBreak.revision, "acknowledging no active eye break is a no-op");
}

runTimerEngineTests();
