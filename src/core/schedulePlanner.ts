import type { ScheduledEvent, ScheduledEventKind, TimerPhase, TimerSnapshot } from "./types.ts";

const MAX_PENDING_EVENTS = 60;
const duration = (snapshot: TimerSnapshot, phase: TimerPhase): number => {
  if (phase === "focus") return snapshot.config.focusDurationMs;
  if (phase === "shortBreak") return snapshot.config.shortBreakDurationMs;
  if (phase === "longBreak") return snapshot.config.longBreakDurationMs;
  return 0;
};

function following(snapshot: TimerSnapshot, phase: TimerPhase, focusCount: number): TimerPhase {
  if (phase === "focus") {
    const completed = focusCount + 1;
    if (completed % snapshot.config.longBreakEvery === 0) return "longBreak";
    if (completed >= snapshot.config.focusSessions) return "complete";
    return "shortBreak";
  }
  if (phase === "shortBreak" || phase === "longBreak") {
    return focusCount >= snapshot.config.focusSessions ? "complete" : "focus";
  }
  return "complete";
}

/**
 * Creates a deterministic UTC event horizon for native alarm/notification
 * adapters. At most 60 future events are returned for iOS pending requests.
 */
export function buildScheduledEvents(
  snapshot: TimerSnapshot,
  nowMs: number,
  maxEvents = MAX_PENDING_EVENTS,
): ScheduledEvent[] {
  if (snapshot.status !== "running" || snapshot.phaseStartedAtMs === null || snapshot.phase === "complete") return [];
  const limit = Math.max(0, Math.min(MAX_PENDING_EVENTS, Math.floor(maxEvents)));
  if (limit === 0) return [];
  const events: ScheduledEvent[] = [];
  const add = (kind: ScheduledEventKind, atMs: number): void => {
    if (atMs <= nowMs) return;
    events.push({ kind, atMs, id: `${snapshot.revision}:${kind}:${atMs}` });
  };

  let phase = snapshot.phase;
  let startAt = snapshot.phaseStartedAtMs;
  let focusCount = snapshot.completedFocusSessions;
  let activeEyeEnd = snapshot.activeEyeBreakEndsAtMs;
  let eyeAnchor = snapshot.eyeBreakAnchorMs;
  let iterations = 0;
  while (phase !== "complete" && iterations++ < 10_000) {
    const phaseEnd = startAt + duration(snapshot, phase);
    if (phase === "focus" && snapshot.config.eyeBreakEnabled && eyeAnchor !== null) {
      let eyeAt = eyeAnchor + snapshot.config.eyeBreakIntervalMs;
      while (eyeAt < phaseEnd) {
        if (eyeAt > nowMs && (activeEyeEnd === null || activeEyeEnd <= eyeAt)) {
          activeEyeEnd = eyeAt + snapshot.config.eyeBreakDurationMs;
          add("eyeBreakStart", eyeAt);
          add("eyeBreakEnd", activeEyeEnd);
        }
        eyeAt += snapshot.config.eyeBreakIntervalMs;
      }
    }
    if (activeEyeEnd !== null && activeEyeEnd > nowMs && activeEyeEnd <= phaseEnd) add("eyeBreakEnd", activeEyeEnd);
    const endKind: ScheduledEventKind = phase === "focus" ? "focusEnd" : phase === "shortBreak" ? "shortBreakEnd" : "longBreakEnd";
    add(endKind, phaseEnd);
    const next = following(snapshot, phase, focusCount);
    if (phase === "focus") focusCount++;
    if (next === "complete") add("sessionComplete", phaseEnd);
    if (!snapshot.config.autoAdvance || next === "complete") break;
    phase = next;
    startAt = phaseEnd;
    eyeAnchor = phase === "focus" ? startAt : null;
    if (phase !== "focus") activeEyeEnd = activeEyeEnd !== null && activeEyeEnd > phaseEnd ? activeEyeEnd : null;
  }

  return events
    .filter((event, index, list) => list.findIndex((other) => other.id === event.id) === index)
    .sort((a, b) => a.atMs - b.atMs || a.kind.localeCompare(b.kind))
    .slice(0, limit);
}
