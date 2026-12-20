import { Eye, Pause, Play, RotateCcw, SkipForward, SlidersHorizontal, X } from 'lucide-react';
import { useState } from 'react';
import type { PresetId, TimerConfig, TimerPhase, TimerSnapshot } from '../core/types.ts';

interface TimerScreenProps {
  snapshot: TimerSnapshot;
  remainingMs: number;
  totalPhaseMs: number;
  nextEyeBreakInMs: number | null;
  resumeNotice: string | null;
  onDismissResumeNotice: () => void;
  onSelectPreset: (preset: PresetId) => void;
  onUpdateCustomConfig: (config: TimerConfig) => void;
  onStart: () => void;
  onPause: () => void;
  onResume: () => void;
  onReset: () => void;
  onSkip: () => void;
}

function formatClock(ms: number): string {
  const totalSec = Math.max(0, Math.ceil(ms / 1000));
  const mins = Math.floor(totalSec / 60);
  const secs = totalSec % 60;
  return `${String(mins).padStart(2, '0')}:${String(secs).padStart(2, '0')}`;
}

function phaseTitle(phase: TimerPhase): string {
  if (phase === 'focus') return 'Focus';
  if (phase === 'shortBreak') return 'Short Break';
  if (phase === 'longBreak') return 'Long Break';
  return 'Session Complete';
}

function clampInt(val: string, min: number, max: number, fallback: number): number {
  const parsed = Number.parseInt(val, 10);
  if (!Number.isFinite(parsed)) return fallback;
  return Math.max(min, Math.min(max, parsed));
}

export function TimerScreen({
  snapshot,
  remainingMs,
  totalPhaseMs,
  nextEyeBreakInMs,
  resumeNotice,
  onDismissResumeNotice,
  onSelectPreset,
  onUpdateCustomConfig,
  onStart,
  onPause,
  onResume,
  onReset,
  onSkip,
}: TimerScreenProps) {
  const [showCustomEditor, setShowCustomEditor] = useState(false);

  const isRunning = snapshot.status === 'running';
  const isPaused = snapshot.status === 'paused';
  const isCompleted = snapshot.status === 'completed' || snapshot.phase === 'complete';
  const isLocked = snapshot.status !== 'idle';

  const progress =
    totalPhaseMs > 0 ? Math.min(1, Math.max(0, (totalPhaseMs - remainingMs) / totalPhaseMs)) : isCompleted ? 1 : 0;

  const radius = 112;
  const circumference = 2 * Math.PI * radius;
  const strokeDashoffset = circumference * (1 - progress);

  const currentCycle = isCompleted
    ? snapshot.config.focusSessions
    : Math.min(snapshot.completedFocusSessions + (snapshot.phase === 'focus' ? 1 : 0), snapshot.config.focusSessions);

  const cfg = snapshot.config;

  const updateCustomMinutes = (field: 'focusDurationMs' | 'shortBreakDurationMs' | 'longBreakDurationMs' | 'eyeBreakIntervalMs', mins: number) => {
    onUpdateCustomConfig({ ...cfg, [field]: mins * 60_000 });
  };

  return (
    <div className="timer-screen">
      {resumeNotice && (
        <div className="resume-notice" role="status">
          <span>{resumeNotice}</span>
          <button type="button" className="icon-btn" onClick={onDismissResumeNotice} aria-label="Dismiss notice">
            <X size={15} />
          </button>
        </div>
      )}

      <div className="preset-bar" role="tablist" aria-label="Timer Mode">
        <button
          type="button"
          role="tab"
          aria-selected={snapshot.presetId === 'work'}
          disabled={isLocked && snapshot.presetId !== 'work'}
          className={`preset-pill ${snapshot.presetId === 'work' ? 'active' : ''}`}
          onClick={() => onSelectPreset('work')}
        >
          Work 25/5
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={snapshot.presetId === 'study'}
          disabled={isLocked && snapshot.presetId !== 'study'}
          className={`preset-pill ${snapshot.presetId === 'study' ? 'active' : ''}`}
          onClick={() => onSelectPreset('study')}
        >
          Study 50/10
        </button>
        <button
          type="button"
          role="tab"
          aria-selected={snapshot.presetId === 'custom'}
          disabled={isLocked && snapshot.presetId !== 'custom'}
          className={`preset-pill ${snapshot.presetId === 'custom' ? 'active' : ''}`}
          onClick={() => {
            onSelectPreset('custom');
            setShowCustomEditor(true);
          }}
        >
          Custom
        </button>
      </div>

      {snapshot.presetId === 'custom' && (
        <div className="custom-panel">
          <button
            type="button"
            className="custom-toggle"
            onClick={() => setShowCustomEditor((v) => !v)}
            aria-expanded={showCustomEditor}
          >
            <SlidersHorizontal size={15} aria-hidden="true" />
            <span>
              Custom: {Math.round(cfg.focusDurationMs / 60_000)}m / {Math.round(cfg.shortBreakDurationMs / 60_000)}m /{' '}
              {Math.round(cfg.longBreakDurationMs / 60_000)}m ({cfg.focusSessions} sessions)
            </span>
          </button>

          {showCustomEditor && (
            <div className="custom-grid">
              <label className="field">
                <span>Focus (min)</span>
                <input
                  type="number"
                  min={1}
                  max={180}
                  disabled={isLocked}
                  value={Math.round(cfg.focusDurationMs / 60_000)}
                  onChange={(e) => updateCustomMinutes('focusDurationMs', clampInt(e.target.value, 1, 180, 25))}
                />
              </label>
              <label className="field">
                <span>Short Break (min)</span>
                <input
                  type="number"
                  min={1}
                  max={60}
                  disabled={isLocked}
                  value={Math.round(cfg.shortBreakDurationMs / 60_000)}
                  onChange={(e) => updateCustomMinutes('shortBreakDurationMs', clampInt(e.target.value, 1, 60, 5))}
                />
              </label>
              <label className="field">
                <span>Long Break (min)</span>
                <input
                  type="number"
                  min={1}
                  max={90}
                  disabled={isLocked}
                  value={Math.round(cfg.longBreakDurationMs / 60_000)}
                  onChange={(e) => updateCustomMinutes('longBreakDurationMs', clampInt(e.target.value, 1, 90, 15))}
                />
              </label>
              <label className="field">
                <span>Sessions</span>
                <input
                  type="number"
                  min={1}
                  max={12}
                  disabled={isLocked}
                  value={cfg.focusSessions}
                  onChange={(e) =>
                    onUpdateCustomConfig({ ...cfg, focusSessions: clampInt(e.target.value, 1, 12, 4) })
                  }
                />
              </label>
              <label className="field">
                <span>20-20-20 Every (min)</span>
                <input
                  type="number"
                  min={1}
                  max={60}
                  disabled={isLocked || !cfg.eyeBreakEnabled}
                  value={Math.round(cfg.eyeBreakIntervalMs / 60_000)}
                  onChange={(e) => updateCustomMinutes('eyeBreakIntervalMs', clampInt(e.target.value, 1, 60, 20))}
                />
              </label>
              <label className="field-check">
                <input
                  type="checkbox"
                  disabled={isLocked}
                  checked={cfg.eyeBreakEnabled}
                  onChange={(e) => onUpdateCustomConfig({ ...cfg, eyeBreakEnabled: e.target.checked })}
                />
                <span>20-20-20 Eye Break</span>
              </label>
              <label className="field-check">
                <input
                  type="checkbox"
                  disabled={isLocked}
                  checked={cfg.autoAdvance}
                  onChange={(e) => onUpdateCustomConfig({ ...cfg, autoAdvance: e.target.checked })}
                />
                <span>Auto-advance phases</span>
              </label>
            </div>
          )}
        </div>
      )}

      <div className={`timer-card phase-${snapshot.phase}`}>
        <div className="phase-header">
          <span className="phase-badge">{phaseTitle(snapshot.phase)}</span>
          <span className="cycle-text tabular-nums">
            Cycle {currentCycle} of {snapshot.config.focusSessions}
          </span>
        </div>

        <div className="ring-container">
          <svg className="progress-ring" viewBox="0 0 260 260" aria-hidden="true">
            <circle className="ring-track" cx="130" cy="130" r={radius} />
            <circle
              className="ring-fill"
              cx="130"
              cy="130"
              r={radius}
              strokeDasharray={circumference}
              strokeDashoffset={strokeDashoffset}
            />
          </svg>
          <div className="ring-center">
            <div className="clock-display tabular-nums" aria-live="off">
              {formatClock(remainingMs)}
            </div>
            <div className="status-subtext">
              {isRunning ? 'Running in background-safe mode' : isPaused ? 'Paused' : isCompleted ? 'All cycles done' : 'Ready'}
            </div>
          </div>
        </div>

        <div className="cycle-dots" aria-label="Completed focus cycles">
          {Array.from({ length: snapshot.config.focusSessions }).map((_, idx) => {
            const done = idx < snapshot.completedFocusSessions;
            const current = !isCompleted && snapshot.phase === 'focus' && idx === snapshot.completedFocusSessions;
            return (
              <span
                key={idx}
                className={`cycle-dot ${done ? 'done' : current ? 'current' : ''}`}
              />
            );
          })}
        </div>

        {nextEyeBreakInMs !== null && (
          <div className="eye-pill tabular-nums">
            <Eye size={14} aria-hidden="true" />
            <span>Next 20-20-20 eye break in {formatClock(nextEyeBreakInMs)}</span>
          </div>
        )}

        <div className="controls-row">
          {!isRunning && !isPaused && !isCompleted && (
            <button type="button" className="btn btn-primary btn-lg" onClick={onStart}>
              <Play size={18} aria-hidden="true" />
              <span>Start Focus</span>
            </button>
          )}
          {isRunning && (
            <button type="button" className="btn btn-primary btn-lg" onClick={onPause}>
              <Pause size={18} aria-hidden="true" />
              <span>Pause</span>
            </button>
          )}
          {isPaused && (
            <button type="button" className="btn btn-primary btn-lg" onClick={onResume}>
              <Play size={18} aria-hidden="true" />
              <span>Resume</span>
            </button>
          )}
          {!isCompleted && (
            <button type="button" className="btn btn-secondary" onClick={onSkip} title="Skip to next phase">
              <SkipForward size={17} aria-hidden="true" />
              <span>Skip</span>
            </button>
          )}
          <button
            type="button"
            className="btn btn-secondary"
            onClick={onReset}
            disabled={snapshot.status === 'idle'}
            title="Reset timer"
          >
            <RotateCcw size={17} aria-hidden="true" />
            <span>Reset</span>
          </button>
        </div>
      </div>
    </div>
  );
}
