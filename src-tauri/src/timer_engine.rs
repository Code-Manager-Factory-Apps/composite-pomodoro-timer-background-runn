use crate::models::{
    CompletedPhaseEntry, CompletedPhaseKind, ReconcileResult, ScheduledEvent, ScheduledEventKind,
    TimerConfig, TimerPhase, TimerSnapshot, TimerStatus, MAX_SCHEDULED_EVENTS,
};

const MAX_RECONCILE_STEPS: usize = 10_000;

/// Computes the next phase and cycle after completing `phase` at `current_cycle`.
/// Returns `None` if the full session is complete.
pub fn next_phase_and_cycle(
    phase: TimerPhase,
    current_cycle: u32,
    config: &TimerConfig,
) -> Option<(TimerPhase, u32)> {
    let total_cycles = config.total_cycles.max(1);
    let cycles_before_long = config.cycles_before_long_break.max(1);

    match phase {
        TimerPhase::Focus => {
            if current_cycle >= total_cycles {
                None
            } else if current_cycle % cycles_before_long == 0 {
                Some((TimerPhase::LongBreak, current_cycle))
            } else {
                Some((TimerPhase::ShortBreak, current_cycle))
            }
        }
        TimerPhase::ShortBreak | TimerPhase::LongBreak => {
            Some((TimerPhase::Focus, current_cycle.saturating_add(1)))
        }
    }
}

fn phase_to_completed_kind(phase: TimerPhase) -> CompletedPhaseKind {
    match phase {
        TimerPhase::Focus => CompletedPhaseKind::Focus,
        TimerPhase::ShortBreak => CompletedPhaseKind::ShortBreak,
        TimerPhase::LongBreak => CompletedPhaseKind::LongBreak,
    }
}

/// Returns remaining milliseconds in the current phase at `now_ms`.
pub fn remaining_phase_ms(snapshot: &TimerSnapshot, now_ms: i64) -> u64 {
    match snapshot.status {
        TimerStatus::Idle => snapshot.phase_duration_ms,
        TimerStatus::Completed => 0,
        TimerStatus::Paused => snapshot
            .paused_remaining_ms
            .unwrap_or(snapshot.phase_duration_ms),
        TimerStatus::Running => match snapshot.phase_started_at_ms {
            Some(started_at) => {
                let end_at = started_at.saturating_add(snapshot.phase_duration_ms as i64);
                if end_at > now_ms {
                    (end_at - now_ms) as u64
                } else {
                    0
                }
            }
            None => snapshot.phase_duration_ms,
        },
    }
}

/// Returns `(ms_until_next_eye_break, ms_remaining_in_active_eye_rest)`.
pub fn remaining_eye_break_ms(
    snapshot: &TimerSnapshot,
    now_ms: i64,
) -> (Option<u64>, Option<u64>) {
    if !snapshot.config.eye_break_enabled || snapshot.phase != TimerPhase::Focus {
        return (None, None);
    }

    match snapshot.status {
        TimerStatus::Idle | TimerStatus::Completed => (None, None),
        TimerStatus::Paused => (
            snapshot.eye_break_paused_remaining_ms,
            snapshot.eye_break_rest_paused_remaining_ms,
        ),
        TimerStatus::Running => {
            let active_rest_rem = snapshot.active_eye_break_ends_at_ms.and_then(|ends_at| {
                if ends_at > now_ms {
                    Some((ends_at - now_ms) as u64)
                } else {
                    None
                }
            });

            let next_break_rem = if active_rest_rem.is_some() {
                None
            } else {
                snapshot.eye_break_anchor_ms.map(|anchor| {
                    let trigger_at =
                        anchor.saturating_add(snapshot.config.eye_break_interval_ms as i64);
                    if trigger_at > now_ms {
                        (trigger_at - now_ms) as u64
                    } else {
                        0
                    }
                })
            };

            (next_break_rem, active_rest_rem)
        }
    }
}

/// Starts or resumes the timer at `now_ms`.
pub fn start_timer(snapshot: &TimerSnapshot, now_ms: i64) -> TimerSnapshot {
    match snapshot.status {
        TimerStatus::Paused => resume_timer(snapshot, now_ms),
        TimerStatus::Running => reconcile(snapshot, now_ms).snapshot,
        TimerStatus::Idle | TimerStatus::Completed => {
            let mut next = snapshot.clone();
            let focus_ms = next.config.focus_duration_ms;
            if snapshot.status == TimerStatus::Completed {
                next.completed_phases_log.clear();
            }
            next.status = TimerStatus::Running;
            next.phase = TimerPhase::Focus;
            next.current_cycle = 1;
            next.phase_duration_ms = focus_ms;
            next.phase_started_at_ms = Some(now_ms);
            next.paused_remaining_ms = None;
            next.eye_break_anchor_ms = if next.config.eye_break_enabled {
                Some(now_ms)
            } else {
                None
            };
            next.active_eye_break_ends_at_ms = None;
            next.eye_break_paused_remaining_ms = None;
            next.eye_break_rest_paused_remaining_ms = None;
            next.last_reconciled_at_ms = now_ms;
            next.updated_at_ms = now_ms;
            next.revision = next.revision.saturating_add(1);
            next
        }
    }
}

/// Pauses a running timer at `now_ms`, freezing exact remaining phase and eye-break milliseconds.
pub fn pause_timer(snapshot: &TimerSnapshot, now_ms: i64) -> TimerSnapshot {
    let reconciled = reconcile(snapshot, now_ms).snapshot;
    if reconciled.status != TimerStatus::Running {
        return reconciled;
    }

    let remaining = remaining_phase_ms(&reconciled, now_ms);
    let mut next = reconciled;
    next.status = TimerStatus::Paused;
    next.paused_remaining_ms = Some(remaining);
    next.phase_started_at_ms = None;

    if next.config.eye_break_enabled && next.phase == TimerPhase::Focus {
        if let Some(ends_at) = next.active_eye_break_ends_at_ms {
            if ends_at > now_ms {
                next.eye_break_rest_paused_remaining_ms = Some((ends_at - now_ms) as u64);
                next.eye_break_paused_remaining_ms = None;
            }
            next.active_eye_break_ends_at_ms = None;
            next.eye_break_anchor_ms = None;
        } else if let Some(anchor) = next.eye_break_anchor_ms {
            let trigger_at = anchor.saturating_add(next.config.eye_break_interval_ms as i64);
            let eye_rem = if trigger_at > now_ms {
                (trigger_at - now_ms) as u64
            } else {
                0
            };
            next.eye_break_paused_remaining_ms = Some(eye_rem);
            next.eye_break_rest_paused_remaining_ms = None;
            next.eye_break_anchor_ms = None;
        }
    } else {
        next.eye_break_anchor_ms = None;
        next.active_eye_break_ends_at_ms = None;
        next.eye_break_paused_remaining_ms = None;
        next.eye_break_rest_paused_remaining_ms = None;
    }

    next.last_reconciled_at_ms = now_ms;
    next.updated_at_ms = now_ms;
    next.revision = next.revision.saturating_add(1);
    next
}

/// Resumes a paused timer at `now_ms`, reconstructing wall-clock start anchors from frozen remaining ms.
pub fn resume_timer(snapshot: &TimerSnapshot, now_ms: i64) -> TimerSnapshot {
    if snapshot.status != TimerStatus::Paused {
        return snapshot.clone();
    }

    let mut next = snapshot.clone();
    let remaining = next.paused_remaining_ms.unwrap_or(next.phase_duration_ms);
    let elapsed = next.phase_duration_ms.saturating_sub(remaining);

    next.status = TimerStatus::Running;
    next.phase_started_at_ms = Some(now_ms.saturating_sub(elapsed as i64));
    next.paused_remaining_ms = None;

    if next.config.eye_break_enabled && next.phase == TimerPhase::Focus {
        if let Some(rest_rem) = next.eye_break_rest_paused_remaining_ms {
            let ends_at = now_ms.saturating_add(rest_rem as i64);
            next.active_eye_break_ends_at_ms = Some(ends_at);
            next.eye_break_anchor_ms = Some(ends_at);
            next.eye_break_rest_paused_remaining_ms = None;
            next.eye_break_paused_remaining_ms = None;
        } else if let Some(eye_rem) = next.eye_break_paused_remaining_ms {
            let elapsed_eye = next.config.eye_break_interval_ms.saturating_sub(eye_rem);
            next.eye_break_anchor_ms = Some(now_ms.saturating_sub(elapsed_eye as i64));
            next.eye_break_paused_remaining_ms = None;
            next.active_eye_break_ends_at_ms = None;
        } else {
            next.eye_break_anchor_ms = Some(now_ms);
            next.active_eye_break_ends_at_ms = None;
        }
    } else {
        next.eye_break_anchor_ms = None;
        next.active_eye_break_ends_at_ms = None;
        next.eye_break_paused_remaining_ms = None;
        next.eye_break_rest_paused_remaining_ms = None;
    }

    next.last_reconciled_at_ms = now_ms;
    next.updated_at_ms = now_ms;
    next.revision = next.revision.saturating_add(1);
    next
}

/// Skips the current active or paused phase at `now_ms`.
pub fn skip_phase(snapshot: &TimerSnapshot, now_ms: i64) -> TimerSnapshot {
    let base = if snapshot.status == TimerStatus::Running {
        reconcile(snapshot, now_ms).snapshot
    } else {
        snapshot.clone()
    };

    if base.status != TimerStatus::Running && base.status != TimerStatus::Paused {
        return base;
    }

    let was_running = base.status == TimerStatus::Running;
    let mut next = base;
    let started_at = next.phase_started_at_ms.unwrap_or(now_ms);
    let actual_elapsed = if was_running && now_ms > started_at {
        (now_ms - started_at) as u64
    } else {
        next.phase_duration_ms
            .saturating_sub(next.paused_remaining_ms.unwrap_or(next.phase_duration_ms))
    };

    next.completed_phases_log.push(CompletedPhaseEntry {
        kind: phase_to_completed_kind(next.phase),
        cycle: next.current_cycle,
        started_at_ms: started_at,
        completed_at_ms: now_ms,
        duration_ms: actual_elapsed,
        was_skipped: true,
    });

    match next_phase_and_cycle(next.phase, next.current_cycle, &next.config) {
        None => {
            next.status = TimerStatus::Completed;
            next.phase_started_at_ms = None;
            next.paused_remaining_ms = None;
            next.eye_break_anchor_ms = None;
            next.active_eye_break_ends_at_ms = None;
            next.eye_break_paused_remaining_ms = None;
            next.eye_break_rest_paused_remaining_ms = None;
        }
        Some((next_phase, next_cycle)) => {
            let next_duration = next.config.duration_for_phase(next_phase);
            next.phase = next_phase;
            next.current_cycle = next_cycle;
            next.phase_duration_ms = next_duration;
            next.active_eye_break_ends_at_ms = None;
            next.eye_break_rest_paused_remaining_ms = None;

            if was_running && next.config.auto_advance {
                next.status = TimerStatus::Running;
                next.phase_started_at_ms = Some(now_ms);
                next.paused_remaining_ms = None;
                next.eye_break_anchor_ms =
                    if next_phase == TimerPhase::Focus && next.config.eye_break_enabled {
                        Some(now_ms)
                    } else {
                        None
                    };
                next.eye_break_paused_remaining_ms = None;
            } else {
                next.status = TimerStatus::Paused;
                next.phase_started_at_ms = None;
                next.paused_remaining_ms = Some(next_duration);
                next.eye_break_anchor_ms = None;
                next.eye_break_paused_remaining_ms =
                    if next_phase == TimerPhase::Focus && next.config.eye_break_enabled {
                        Some(next.config.eye_break_interval_ms)
                    } else {
                        None
                    };
            }
        }
    }

    next.last_reconciled_at_ms = now_ms;
    next.updated_at_ms = now_ms;
    next.revision = next.revision.saturating_add(1);
    next
}

/// Resets the timer back to Idle at cycle 1 Focus.
pub fn reset_timer(snapshot: &TimerSnapshot, now_ms: i64) -> TimerSnapshot {
    let mut next = snapshot.clone();
    next.status = TimerStatus::Idle;
    next.phase = TimerPhase::Focus;
    next.current_cycle = 1;
    next.phase_duration_ms = next.config.focus_duration_ms;
    next.phase_started_at_ms = None;
    next.paused_remaining_ms = None;
    next.eye_break_anchor_ms = None;
    next.active_eye_break_ends_at_ms = None;
    next.eye_break_paused_remaining_ms = None;
    next.eye_break_rest_paused_remaining_ms = None;
    next.completed_phases_log.clear();
    next.last_reconciled_at_ms = now_ms;
    next.updated_at_ms = now_ms;
    next.revision = next.revision.saturating_add(1);
    next
}

/// Advances 20-20-20 eye-break intervals up to `limit_ms` within an active Focus phase.
fn reconcile_eye_breaks_in_focus(
    snapshot: &mut TimerSnapshot,
    limit_ms: i64,
    phase_end_ms: i64,
    newly_completed: &mut Vec<CompletedPhaseEntry>,
    triggered_count: &mut u32,
    completed_count: &mut u32,
) -> bool {
    if !snapshot.config.eye_break_enabled
        || snapshot.phase != TimerPhase::Focus
        || snapshot.config.eye_break_interval_ms == 0
    {
        return false;
    }

    let mut eye_changed = false;
    let interval_ms = snapshot.config.eye_break_interval_ms as i64;
    let rest_ms = snapshot.config.eye_break_duration_ms as i64;

    // 1. Finish any currently active 20-second eye rest if its end time has passed.
    if let Some(rest_end) = snapshot.active_eye_break_ends_at_ms {
        if rest_end <= limit_ms {
            let entry = CompletedPhaseEntry {
                kind: CompletedPhaseKind::EyeBreak,
                cycle: snapshot.current_cycle,
                started_at_ms: rest_end.saturating_sub(rest_ms),
                completed_at_ms: rest_end,
                duration_ms: snapshot.config.eye_break_duration_ms,
                was_skipped: false,
            };
            snapshot.completed_phases_log.push(entry.clone());
            newly_completed.push(entry);
            *completed_count = completed_count.saturating_add(1);
            snapshot.active_eye_break_ends_at_ms = None;
            snapshot.eye_break_anchor_ms = Some(rest_end);
            eye_changed = true;
        } else {
            return false;
        }
    }

    // 2. Process all 20-minute eye-break triggers strictly before phase_end_ms and <= limit_ms.
    let mut steps = 0usize;
    while let Some(anchor) = snapshot.eye_break_anchor_ms {
        if steps >= MAX_RECONCILE_STEPS {
            break;
        }
        steps += 1;

        let trigger_at = anchor.saturating_add(interval_ms);
        if trigger_at > limit_ms || trigger_at >= phase_end_ms {
            break;
        }

        *triggered_count = triggered_count.saturating_add(1);
        eye_changed = true;

        let rest_end = trigger_at.saturating_add(rest_ms);
        if rest_end <= limit_ms && rest_end <= phase_end_ms {
            let entry = CompletedPhaseEntry {
                kind: CompletedPhaseKind::EyeBreak,
                cycle: snapshot.current_cycle,
                started_at_ms: trigger_at,
                completed_at_ms: rest_end,
                duration_ms: snapshot.config.eye_break_duration_ms,
                was_skipped: false,
            };
            snapshot.completed_phases_log.push(entry.clone());
            newly_completed.push(entry);
            *completed_count = completed_count.saturating_add(1);
            snapshot.eye_break_anchor_ms = Some(rest_end);
        } else if limit_ms < phase_end_ms {
            snapshot.active_eye_break_ends_at_ms = Some(rest_end);
            snapshot.eye_break_anchor_ms = Some(rest_end);
            break;
        } else {
            // Phase ended while eye rest was still in progress; clear active rest on phase end.
            snapshot.eye_break_anchor_ms = Some(rest_end);
            break;
        }
    }

    eye_changed
}

/// Pure deterministic wall-clock reconciliation.
/// Fast-forwards through all elapsed phase boundaries and 20-20-20 eye-break intervals up to `now_ms`.
pub fn reconcile(snapshot: &TimerSnapshot, now_ms: i64) -> ReconcileResult {
    if snapshot.status != TimerStatus::Running {
        return ReconcileResult {
            snapshot: snapshot.clone(),
            newly_completed_phases: Vec::new(),
            eye_breaks_triggered: 0,
            eye_breaks_completed: 0,
            changed: false,
        };
    }

    let mut current = snapshot.clone();
    let mut newly_completed = Vec::new();
    let mut eye_breaks_triggered = 0u32;
    let mut eye_breaks_completed = 0u32;
    let mut changed = false;

    for _ in 0..MAX_RECONCILE_STEPS {
        if current.status != TimerStatus::Running {
            break;
        }

        let Some(started_at) = current.phase_started_at_ms else {
            break;
        };

        // Guard against backward wall-clock skew: never underflow elapsed time.
        if now_ms < started_at {
            break;
        }

        let phase_end_ms = started_at.saturating_add(current.phase_duration_ms as i64);
        let eye_limit_ms = now_ms.min(phase_end_ms);

        if reconcile_eye_breaks_in_focus(
            &mut current,
            eye_limit_ms,
            phase_end_ms,
            &mut newly_completed,
            &mut eye_breaks_triggered,
            &mut eye_breaks_completed,
        ) {
            changed = true;
        }

        if now_ms < phase_end_ms {
            break;
        }

        // Phase completed at `phase_end_ms`.
        let entry = CompletedPhaseEntry {
            kind: phase_to_completed_kind(current.phase),
            cycle: current.current_cycle,
            started_at_ms: started_at,
            completed_at_ms: phase_end_ms,
            duration_ms: current.phase_duration_ms,
            was_skipped: false,
        };
        current.completed_phases_log.push(entry.clone());
        newly_completed.push(entry);
        changed = true;

        match next_phase_and_cycle(current.phase, current.current_cycle, &current.config) {
            None => {
                current.status = TimerStatus::Completed;
                current.phase_started_at_ms = None;
                current.paused_remaining_ms = None;
                current.eye_break_anchor_ms = None;
                current.active_eye_break_ends_at_ms = None;
                current.eye_break_paused_remaining_ms = None;
                current.eye_break_rest_paused_remaining_ms = None;
                break;
            }
            Some((next_phase, next_cycle)) => {
                let next_duration = current.config.duration_for_phase(next_phase);
                current.phase = next_phase;
                current.current_cycle = next_cycle;
                current.phase_duration_ms = next_duration;
                current.active_eye_break_ends_at_ms = None;
                current.eye_break_rest_paused_remaining_ms = None;

                if current.config.auto_advance {
                    current.phase_started_at_ms = Some(phase_end_ms);
                    current.paused_remaining_ms = None;
                    current.eye_break_anchor_ms =
                        if next_phase == TimerPhase::Focus && current.config.eye_break_enabled {
                            Some(phase_end_ms)
                        } else {
                            None
                        };
                    current.eye_break_paused_remaining_ms = None;
                } else {
                    current.status = TimerStatus::Paused;
                    current.phase_started_at_ms = None;
                    current.paused_remaining_ms = Some(next_duration);
                    current.eye_break_anchor_ms = None;
                    current.eye_break_paused_remaining_ms =
                        if next_phase == TimerPhase::Focus && current.config.eye_break_enabled {
                            Some(current.config.eye_break_interval_ms)
                        } else {
                            None
                        };
                    break;
                }
            }
        }
    }

    current.last_reconciled_at_ms = now_ms;
    if changed {
        current.updated_at_ms = now_ms;
        current.revision = current.revision.saturating_add(1);
    }

    ReconcileResult {
        snapshot: current,
        newly_completed_phases: newly_completed,
        eye_breaks_triggered,
        eye_breaks_completed,
        changed,
    }
}

fn event_kind_slug(kind: ScheduledEventKind) -> &'static str {
    match kind {
        ScheduledEventKind::FocusComplete => "focus-complete",
        ScheduledEventKind::ShortBreakComplete => "short-break-complete",
        ScheduledEventKind::LongBreakComplete => "long-break-complete",
        ScheduledEventKind::SessionComplete => "session-complete",
        ScheduledEventKind::EyeBreakStart => "eye-break-start",
        ScheduledEventKind::EyeBreakEnd => "eye-break-end",
    }
}

fn build_event(
    kind: ScheduledEventKind,
    trigger_at_ms: i64,
    cycle: u32,
    total_cycles: u32,
) -> ScheduledEvent {
    let (title, body) = match kind {
        ScheduledEventKind::FocusComplete => (
            "Focus phase complete".to_string(),
            format!("Cycle {cycle} of {total_cycles} finished. Time for a break."),
        ),
        ScheduledEventKind::ShortBreakComplete => (
            "Short break complete".to_string(),
            format!("Break finished. Ready for cycle {}.", cycle + 1),
        ),
        ScheduledEventKind::LongBreakComplete => (
            "Long break complete".to_string(),
            format!("Long break finished. Ready for cycle {}.", cycle + 1),
        ),
        ScheduledEventKind::SessionComplete => (
            "Session complete!".to_string(),
            format!("All {total_cycles} Pomodoro cycles completed."),
        ),
        ScheduledEventKind::EyeBreakStart => (
            "20-20-20 Eye Break".to_string(),
            "Look at something 20 feet away for 20 seconds.".to_string(),
        ),
        ScheduledEventKind::EyeBreakEnd => (
            "Eye break complete".to_string(),
            "20-second eye rest finished. Back to focus.".to_string(),
        ),
    };

    ScheduledEvent {
        id: format!("evt-{}-{}-{}", event_kind_slug(kind), cycle, trigger_at_ms),
        kind,
        trigger_at_ms,
        cycle,
        title,
        body,
    }
}

/// Deterministic event-horizon planner: computes up to `MAX_SCHEDULED_EVENTS` (60)
/// upcoming UTC trigger timestamps for phase transitions, session completion, and 20-20-20 events.
pub fn build_scheduled_events(snapshot: &TimerSnapshot, now_ms: i64) -> Vec<ScheduledEvent> {
    let reconciled = reconcile(snapshot, now_ms).snapshot;
    if reconciled.status != TimerStatus::Running {
        return Vec::new();
    }

    let Some(mut sim_phase_start) = reconciled.phase_started_at_ms else {
        return Vec::new();
    };

    let mut sim_phase = reconciled.phase;
    let mut sim_cycle = reconciled.current_cycle;
    let mut sim_duration = reconciled.phase_duration_ms;
    let mut sim_eye_anchor = reconciled.eye_break_anchor_ms;
    let mut sim_active_eye_end = reconciled.active_eye_break_ends_at_ms;
    let config = &reconciled.config;
    let total_cycles = config.total_cycles.max(1);

    let mut events = Vec::new();

    for _ in 0..MAX_SCHEDULED_EVENTS {
        let phase_end_ms = sim_phase_start.saturating_add(sim_duration as i64);

        // Schedule 20-20-20 eye breaks within Focus phases.
        if sim_phase == TimerPhase::Focus
            && config.eye_break_enabled
            && config.eye_break_interval_ms > 0
        {
            if let Some(rest_end) = sim_active_eye_end.take() {
                if rest_end > now_ms && rest_end <= phase_end_ms {
                    events.push(build_event(
                        ScheduledEventKind::EyeBreakEnd,
                        rest_end,
                        sim_cycle,
                        total_cycles,
                    ));
                }
                sim_eye_anchor = Some(rest_end);
            }

            let interval_ms = config.eye_break_interval_ms as i64;
            let rest_ms = config.eye_break_duration_ms as i64;
            let mut eye_steps = 0usize;
            while let Some(anchor) = sim_eye_anchor {
                if eye_steps >= MAX_SCHEDULED_EVENTS || events.len() >= MAX_SCHEDULED_EVENTS * 2 {
                    break;
                }
                eye_steps += 1;

                let trigger_at = anchor.saturating_add(interval_ms);
                if trigger_at >= phase_end_ms {
                    break;
                }

                if trigger_at > now_ms {
                    events.push(build_event(
                        ScheduledEventKind::EyeBreakStart,
                        trigger_at,
                        sim_cycle,
                        total_cycles,
                    ));
                }

                let rest_end = trigger_at.saturating_add(rest_ms);
                if rest_end > now_ms && rest_end <= phase_end_ms {
                    events.push(build_event(
                        ScheduledEventKind::EyeBreakEnd,
                        rest_end,
                        sim_cycle,
                        total_cycles,
                    ));
                }
                sim_eye_anchor = Some(rest_end);
            }
        }

        let next = next_phase_and_cycle(sim_phase, sim_cycle, config);
        let phase_kind = match (&sim_phase, &next) {
            (TimerPhase::Focus, None) => ScheduledEventKind::SessionComplete,
            (TimerPhase::Focus, Some(_)) => ScheduledEventKind::FocusComplete,
            (TimerPhase::ShortBreak, _) => ScheduledEventKind::ShortBreakComplete,
            (TimerPhase::LongBreak, _) => ScheduledEventKind::LongBreakComplete,
        };

        if phase_end_ms > now_ms {
            events.push(build_event(
                phase_kind,
                phase_end_ms,
                sim_cycle,
                total_cycles,
            ));
        }

        if !config.auto_advance {
            break;
        }

        match next {
            None => break,
            Some((next_phase, next_cycle)) => {
                sim_phase = next_phase;
                sim_cycle = next_cycle;
                sim_duration = config.duration_for_phase(next_phase);
                sim_phase_start = phase_end_ms;
                sim_eye_anchor = if next_phase == TimerPhase::Focus && config.eye_break_enabled {
                    Some(phase_end_ms)
                } else {
                    None
                };
            }
        }

        if events.len() >= MAX_SCHEDULED_EVENTS {
            break;
        }
    }

    events.sort_by(|a, b| {
        a.trigger_at_ms
            .cmp(&b.trigger_at_ms)
            .then_with(|| a.id.cmp(&b.id))
    });
    events.truncate(MAX_SCHEDULED_EVENTS);
    events
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{TimerMode, DEFAULT_EYE_BREAK_DURATION_MS, DEFAULT_EYE_BREAK_INTERVAL_MS};

    fn study_snapshot() -> TimerSnapshot {
        TimerSnapshot {
            mode: TimerMode::Study,
            preset_id: "study-default".to_string(),
            config: TimerConfig::study_default(),
            phase_duration_ms: TimerConfig::study_default().focus_duration_ms,
            ..TimerSnapshot::default()
        }
    }

    #[test]
    fn start_pause_resume_preserves_remaining_and_eye_break() {
        let t0 = 1_700_000_000_000i64;
        let base = TimerSnapshot::default();
        let running = start_timer(&base, t0);
        assert_eq!(running.status, TimerStatus::Running);
        assert_eq!(remaining_phase_ms(&running, t0), 25 * 60 * 1000);

        // Pause after 10 minutes
        let t1 = t0 + 10 * 60 * 1000;
        let paused = pause_timer(&running, t1);
        assert_eq!(paused.status, TimerStatus::Paused);
        assert_eq!(paused.paused_remaining_ms, Some(15 * 60 * 1000));
        assert_eq!(paused.eye_break_paused_remaining_ms, Some(10 * 60 * 1000));

        // Time passes while paused (e.g. 2 hours app closed): remaining must stay frozen
        let t2 = t1 + 2 * 60 * 60 * 1000;
        let reconciled_paused = reconcile(&paused, t2);
        assert!(!reconciled_paused.changed);
        assert_eq!(remaining_phase_ms(&reconciled_paused.snapshot, t2), 15 * 60 * 1000);

        // Resume at t2
        let resumed = resume_timer(&paused, t2);
        assert_eq!(resumed.status, TimerStatus::Running);
        assert_eq!(remaining_phase_ms(&resumed, t2), 15 * 60 * 1000);
        let (eye_rem, rest_rem) = remaining_eye_break_ms(&resumed, t2);
        assert_eq!(eye_rem, Some(10 * 60 * 1000));
        assert_eq!(rest_rem, None);
    }

    #[test]
    fn study_50m_focus_schedules_20m_and_40m_eye_breaks_and_horizon_cap() {
        let t0 = 1_700_000_000_000i64;
        let running = start_timer(&study_snapshot(), t0);
        let events = build_scheduled_events(&running, t0);

        assert!(!events.is_empty());
        assert!(events.len() <= MAX_SCHEDULED_EVENTS);

        let eye_starts: Vec<i64> = events
            .iter()
            .filter(|e| e.kind == ScheduledEventKind::EyeBreakStart && e.cycle == 1)
            .map(|e| e.trigger_at_ms - t0)
            .collect();

        // 20m and 40m + 20s (because anchor advances to rest_end = 20m+20s, next is 40m+20s)
        assert_eq!(
            eye_starts,
            vec![
                DEFAULT_EYE_BREAK_INTERVAL_MS as i64,
                (DEFAULT_EYE_BREAK_INTERVAL_MS * 2 + DEFAULT_EYE_BREAK_DURATION_MS) as i64
            ]
        );

        let first_focus_end = events
            .iter()
            .find(|e| e.kind == ScheduledEventKind::FocusComplete && e.cycle == 1)
            .expect("focus complete event");
        assert_eq!(first_focus_end.trigger_at_ms - t0, 50 * 60 * 1000);
    }

    #[test]
    fn reconcile_across_reboot_fast_forwards_multiple_phases_and_completes_session() {
        let t0 = 1_700_000_000_000i64;
        let mut snap = TimerSnapshot::default();
        snap.config.total_cycles = 2;
        snap.config.cycles_before_long_break = 4;
        let running = start_timer(&snap, t0);

        // Total session: 25m focus + 5m short break + 25m focus = 55m
        let t_after_31m = t0 + 31 * 60 * 1000;
        let mid = reconcile(&running, t_after_31m);
        assert!(mid.changed);
        assert_eq!(mid.snapshot.status, TimerStatus::Running);
        assert_eq!(mid.snapshot.phase, TimerPhase::Focus);
        assert_eq!(mid.snapshot.current_cycle, 2);
        assert_eq!(remaining_phase_ms(&mid.snapshot, t_after_31m), 24 * 60 * 1000);

        // Reboot/reopen after 90m: entire session completed at 55m
        let t_after_90m = t0 + 90 * 60 * 1000;
        let done = reconcile(&running, t_after_90m);
        assert!(done.changed);
        assert_eq!(done.snapshot.status, TimerStatus::Completed);
        assert_eq!(remaining_phase_ms(&done.snapshot, t_after_90m), 0);
        assert!(done
            .newly_completed_phases
            .iter()
            .any(|p| p.kind == CompletedPhaseKind::Focus && p.cycle == 2));
    }

    #[test]
    fn non_auto_advance_pauses_at_next_phase_boundary() {
        let t0 = 1_700_000_000_000i64;
        let mut snap = TimerSnapshot::default();
        snap.config.auto_advance = false;
        let running = start_timer(&snap, t0);

        let t_after_30m = t0 + 30 * 60 * 1000;
        let res = reconcile(&running, t_after_30m);
        assert!(res.changed);
        assert_eq!(res.snapshot.status, TimerStatus::Paused);
        assert_eq!(res.snapshot.phase, TimerPhase::ShortBreak);
        assert_eq!(res.snapshot.paused_remaining_ms, Some(5 * 60 * 1000));
    }

    #[test]
    fn skip_and_reset_update_state_cleanly() {
        let t0 = 1_700_000_000_000i64;
        let running = start_timer(&TimerSnapshot::default(), t0);
        let skipped = skip_phase(&running, t0 + 60_000);
        assert_eq!(skipped.phase, TimerPhase::ShortBreak);
        assert_eq!(skipped.completed_phases_log.len(), 1);
        assert!(skipped.completed_phases_log[0].was_skipped);

        let reset = reset_timer(&skipped, t0 + 120_000);
        assert_eq!(reset.status, TimerStatus::Idle);
        assert_eq!(reset.phase, TimerPhase::Focus);
        assert_eq!(reset.current_cycle, 1);
        assert!(reset.completed_phases_log.is_empty());
    }

    #[test]
    fn event_horizon_never_exceeds_60_events() {
        let t0 = 1_700_000_000_000i64;
        let mut snap = study_snapshot();
        snap.config.total_cycles = 50;
        let running = start_timer(&snap, t0);
        let events = build_scheduled_events(&running, t0);
        assert_eq!(events.len(), MAX_SCHEDULED_EVENTS);
        assert!(events.windows(2).all(|w| w[0].trigger_at_ms <= w[1].trigger_at_ms));
    }
}
