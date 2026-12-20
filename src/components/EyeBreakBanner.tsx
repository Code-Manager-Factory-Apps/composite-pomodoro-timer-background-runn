import { Eye, CheckCircle2 } from 'lucide-react';

interface EyeBreakBannerProps {
  visible: boolean;
  remainingMs: number;
  totalDurationMs: number;
  isPaused: boolean;
  onDismiss: () => void;
}

export function EyeBreakBanner({
  visible,
  remainingMs,
  totalDurationMs,
  isPaused,
  onDismiss,
}: EyeBreakBannerProps) {
  if (!visible) return null;

  const secondsLeft = Math.max(1, Math.ceil(remainingMs / 1000));
  const safeTotal = Math.max(1000, totalDurationMs);
  const progressPct = Math.min(100, Math.max(0, ((safeTotal - remainingMs) / safeTotal) * 100));

  return (
    <div className="eye-banner" role="dialog" aria-label="20-20-20 Eye Break">
      <div className="eye-banner-header">
        <div className="eye-banner-title">
          <Eye size={20} aria-hidden="true" />
          <span>20-20-20 Eye Break</span>
        </div>
        <span className="eye-banner-countdown tabular-nums">
          {secondsLeft}s {isPaused ? '(Paused)' : ''}
        </span>
      </div>
      <p className="eye-banner-desc">
        Look at an object at least <strong>20 feet (6 meters)</strong> away to relax your eyes.
      </p>
      <div className="eye-progress-track" aria-hidden="true">
        <div className="eye-progress-fill" style={{ width: `${progressPct}%` }} />
      </div>
      <div className="eye-banner-actions">
        <button type="button" className="btn btn-eye-done" onClick={onDismiss}>
          <CheckCircle2 size={16} aria-hidden="true" />
          <span>Done / Dismiss</span>
        </button>
      </div>
    </div>
  );
}
