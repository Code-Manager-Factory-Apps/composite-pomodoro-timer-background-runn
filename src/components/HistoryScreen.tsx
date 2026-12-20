import { Download, Share2, Trash2, Upload, History } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { PersistedHistoryItem } from '../hooks/useBackgroundTimer.ts';
import { loadBackupFile, saveBackupFile, shareBackup, storage } from '../storage/index.ts';

interface HistoryScreenProps {
  history: PersistedHistoryItem[];
  onReloadStorage: () => Promise<void>;
  onClearHistory: () => Promise<void>;
}

function kindLabel(kind: PersistedHistoryItem['kind']): string {
  if (kind === 'focus') return 'Focus';
  if (kind === 'shortBreak') return 'Short Break';
  if (kind === 'longBreak') return 'Long Break';
  return '20-20-20 Eye Break';
}

function formatDuration(startedAtMs: number, completedAtMs: number): string {
  const sec = Math.max(0, Math.round((completedAtMs - startedAtMs) / 1000));
  if (sec < 60) return `${sec}s`;
  const min = Math.round(sec / 60);
  return `${min}m`;
}

function formatTimestamp(ms: number): string {
  return new Date(ms).toLocaleString([], {
    month: 'short',
    day: 'numeric',
    hour: '2-digit',
    minute: '2-digit',
  });
}

export function HistoryScreen({ history, onReloadStorage, onClearHistory }: HistoryScreenProps) {
  const [feedback, setFeedback] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [todayMs] = useState(() => {
    const startOfToday = new Date();
    startOfToday.setHours(0, 0, 0, 0);
    return startOfToday.getTime();
  });

  const stats = useMemo(() => {
    let todayFocusCount = 0;
    let todayFocusMinutes = 0;
    let todayEyeBreaks = 0;

    for (const item of history) {
      if (item.completedAtMs < todayMs) continue;
      if (item.kind === 'focus') {
        todayFocusCount += 1;
        todayFocusMinutes += Math.max(0, Math.round((item.completedAtMs - item.startedAtMs) / 60_000));
      } else if (item.kind === 'eyeBreak') {
        todayEyeBreaks += 1;
      }
    }
    return { todayFocusCount, todayFocusMinutes, todayEyeBreaks };
  }, [history, todayMs]);

  const handleExport = async () => {
    setBusy(true);
    setFeedback(null);
    try {
      await saveBackupFile(storage);
      setFeedback('Backup exported as JSON.');
    } catch (err) {
      setFeedback(err instanceof Error ? err.message : 'Export failed.');
    } finally {
      setBusy(false);
    }
  };

  const handleShare = async () => {
    setBusy(true);
    setFeedback(null);
    try {
      await shareBackup(storage);
      setFeedback('Backup shared.');
    } catch (err) {
      setFeedback(err instanceof Error ? err.message : 'Share cancelled or failed.');
    } finally {
      setBusy(false);
    }
  };

  const handleImport = async () => {
    setBusy(true);
    setFeedback(null);
    try {
      const imported = await loadBackupFile(storage);
      if (imported) {
        await onReloadStorage();
        setFeedback('Backup imported and reconciled successfully.');
      }
    } catch (err) {
      setFeedback(err instanceof Error ? err.message : 'Import failed.');
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="screen-stack">
      <section className="stats-grid" aria-label="Today Summary">
        <div className="stat-card">
          <div className="stat-value tabular-nums">{stats.todayFocusCount}</div>
          <div className="stat-label">Focus Today</div>
        </div>
        <div className="stat-card">
          <div className="stat-value tabular-nums">{stats.todayFocusMinutes}m</div>
          <div className="stat-label">Focus Minutes</div>
        </div>
        <div className="stat-card">
          <div className="stat-value tabular-nums">{stats.todayEyeBreaks}</div>
          <div className="stat-label">Eye Breaks</div>
        </div>
      </section>

      <section className="card">
        <div className="card-header">
          <History size={18} aria-hidden="true" />
          <h2>Portable Backup (Tier 1 Local JSON)</h2>
        </div>
        <p className="toggle-sub">
          All data stays on your device. Export or import a validated JSON backup at any time.
        </p>
        <div className="inline-actions">
          <button type="button" className="btn btn-secondary" disabled={busy} onClick={() => void handleExport()}>
            <Download size={15} aria-hidden="true" />
            <span>Export JSON</span>
          </button>
          <button type="button" className="btn btn-secondary" disabled={busy} onClick={() => void handleShare()}>
            <Share2 size={15} aria-hidden="true" />
            <span>Share</span>
          </button>
          <button type="button" className="btn btn-secondary" disabled={busy} onClick={() => void handleImport()}>
            <Upload size={15} aria-hidden="true" />
            <span>Import JSON</span>
          </button>
        </div>
        {feedback && <p className="feedback-text" role="status">{feedback}</p>}
      </section>

      <section className="card">
        <div className="card-header-between">
          <h2>Completed Phases ({history.length})</h2>
          {history.length > 0 && (
            <button
              type="button"
              className="btn btn-ghost"
              onClick={() => {
                void onClearHistory();
                setFeedback('History cleared.');
              }}
            >
              <Trash2 size={15} aria-hidden="true" />
              <span>Clear</span>
            </button>
          )}
        </div>

        {history.length === 0 ? (
          <p className="empty-text">No completed phases yet. Start a focus session to record history.</p>
        ) : (
          <ul className="history-list">
            {history.slice(0, 100).map((item) => (
              <li key={item.id} className="history-item">
                <div>
                  <span className={`history-tag tag-${item.kind}`}>{kindLabel(item.kind)}</span>
                  <span className="history-preset">{item.presetId}</span>
                </div>
                <div className="history-meta tabular-nums">
                  <span>{formatDuration(item.startedAtMs, item.completedAtMs)}</span>
                  <span>{formatTimestamp(item.completedAtMs)}</span>
                </div>
              </li>
            ))}
          </ul>
        )}
      </section>
    </div>
  );
}
