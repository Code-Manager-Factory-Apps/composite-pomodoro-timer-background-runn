import { Clock, History, Settings, ShieldAlert, ShieldCheck } from 'lucide-react';
import { useState } from 'react';
import { BackgroundStatusSheet } from './components/BackgroundStatusSheet.tsx';
import { EyeBreakBanner } from './components/EyeBreakBanner.tsx';
import { HistoryScreen } from './components/HistoryScreen.tsx';
import { SettingsScreen } from './components/SettingsScreen.tsx';
import { TimerScreen } from './components/TimerScreen.tsx';
import { useBackgroundTimer } from './hooks/useBackgroundTimer.ts';

type TabId = 'timer' | 'history' | 'settings';

export function App() {
  const [activeTab, setActiveTab] = useState<TabId>('timer');
  const [statusSheetOpen, setStatusSheetOpen] = useState(false);

  const timer = useBackgroundTimer();

  const backgroundHealthy =
    timer.capabilities.notificationsGranted &&
    (!timer.capabilities.supportsExactAlarms || timer.capabilities.exactAlarmGranted);

  return (
    <div className="app-shell">
      <header className="app-header">
        <div className="brand">
          <span className="brand-title">Composite Pomodoro</span>
          <span className="brand-sub">Work · Study · 20-20-20</span>
        </div>

        <button
          type="button"
          className={`status-pill ${backgroundHealthy ? 'status-ok' : 'status-warn'}`}
          onClick={() => setStatusSheetOpen(true)}
        >
          {backgroundHealthy ? (
            <ShieldCheck size={15} aria-hidden="true" />
          ) : (
            <ShieldAlert size={15} aria-hidden="true" />
          )}
          <span>{backgroundHealthy ? 'Background Ready' : 'Check Permissions'}</span>
        </button>
      </header>

      <main className="app-main">
        <EyeBreakBanner
          visible={timer.isEyeBreakActive}
          remainingMs={timer.eyeBreakRemainingMs}
          totalDurationMs={timer.snapshot.config.eyeBreakDurationMs}
          isPaused={timer.snapshot.status === 'paused'}
          onDismiss={timer.dismissEyeBreak}
        />

        {!timer.isLoaded ? (
          <div className="loading-card">Restoring timer state…</div>
        ) : activeTab === 'timer' ? (
          <TimerScreen
            snapshot={timer.snapshot}
            remainingMs={timer.remainingMs}
            totalPhaseMs={timer.totalPhaseMs}
            nextEyeBreakInMs={timer.nextEyeBreakInMs}
            resumeNotice={timer.resumeNotice}
            onDismissResumeNotice={timer.dismissResumeNotice}
            onSelectPreset={timer.selectPreset}
            onUpdateCustomConfig={timer.updateCustomConfig}
            onStart={timer.startTimer}
            onPause={timer.pauseTimer}
            onResume={timer.resumeTimer}
            onReset={timer.resetTimer}
            onSkip={timer.skipPhase}
          />
        ) : activeTab === 'history' ? (
          <HistoryScreen
            history={timer.history}
            onReloadStorage={timer.reloadFromStorage}
            onClearHistory={timer.clearHistory}
          />
        ) : (
          <SettingsScreen
            settings={timer.settings}
            capabilities={timer.capabilities}
            onUpdateSettings={timer.updateAppSettings}
            onRequestPermissions={() => void timer.requestBackgroundPermissions()}
            onOpenBackgroundSheet={() => setStatusSheetOpen(true)}
          />
        )}
      </main>

      <nav className="bottom-nav" aria-label="Primary Navigation">
        <button
          type="button"
          className={`nav-item ${activeTab === 'timer' ? 'active' : ''}`}
          onClick={() => setActiveTab('timer')}
        >
          <Clock size={18} aria-hidden="true" />
          <span>Timer</span>
        </button>
        <button
          type="button"
          className={`nav-item ${activeTab === 'history' ? 'active' : ''}`}
          onClick={() => setActiveTab('history')}
        >
          <History size={18} aria-hidden="true" />
          <span>History</span>
        </button>
        <button
          type="button"
          className={`nav-item ${activeTab === 'settings' ? 'active' : ''}`}
          onClick={() => setActiveTab('settings')}
        >
          <Settings size={18} aria-hidden="true" />
          <span>Settings</span>
        </button>
      </nav>

      <BackgroundStatusSheet
        open={statusSheetOpen}
        capabilities={timer.capabilities}
        onClose={() => setStatusSheetOpen(false)}
        onRequestPermissions={() => void timer.requestBackgroundPermissions()}
      />
    </div>
  );
}

export default App;
