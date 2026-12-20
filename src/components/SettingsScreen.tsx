import { Bell, Shield, Volume2, Play, Info } from 'lucide-react';
import { chimeEngine } from '../audio/chimeEngine.ts';
import type { AppSettings, BackgroundCapabilities } from '../hooks/useBackgroundTimer.ts';

interface SettingsScreenProps {
  settings: AppSettings;
  capabilities: BackgroundCapabilities;
  onUpdateSettings: (patch: Partial<AppSettings>) => void;
  onRequestPermissions: () => void;
  onOpenBackgroundSheet: () => void;
}

export function SettingsScreen({
  settings,
  capabilities,
  onUpdateSettings,
  onRequestPermissions,
  onOpenBackgroundSheet,
}: SettingsScreenProps) {
  return (
    <div className="screen-stack">
      <section className="card">
        <div className="card-header">
          <Volume2 size={18} aria-hidden="true" />
          <h2>Audio &amp; Chimes (Offline)</h2>
        </div>

        <label className="toggle-row">
          <div>
            <div className="toggle-title">Phase Completion Chimes</div>
            <div className="toggle-sub">Play synthesized Web Audio chimes when focus or break ends.</div>
          </div>
          <input
            type="checkbox"
            checked={settings.soundEnabled}
            onChange={(e) => onUpdateSettings({ soundEnabled: e.target.checked })}
          />
        </label>

        <label className="toggle-row">
          <div>
            <div className="toggle-title">20-20-20 Eye-Break Chimes</div>
            <div className="toggle-sub">Gentle chime when a 20-second eye rest begins and ends.</div>
          </div>
          <input
            type="checkbox"
            checked={settings.eyeBreakChimeEnabled}
            disabled={!settings.soundEnabled}
            onChange={(e) => onUpdateSettings({ eyeBreakChimeEnabled: e.target.checked })}
          />
        </label>

        <div className="inline-actions">
          <button
            type="button"
            className="btn btn-secondary"
            onClick={() => {
              chimeEngine.unlock();
              chimeEngine.play('focusEnd');
            }}
          >
            <Play size={15} aria-hidden="true" />
            <span>Test Chime</span>
          </button>
        </div>
      </section>

      <section className="card">
        <div className="card-header">
          <Bell size={18} aria-hidden="true" />
          <h2>Notifications &amp; Background Execution</h2>
        </div>

        <label className="toggle-row">
          <div>
            <div className="toggle-title">Background Notifications</div>
            <div className="toggle-sub">Deliver phase-end and 20-20-20 alerts while locked or closed.</div>
          </div>
          <input
            type="checkbox"
            checked={settings.notificationsEnabled}
            onChange={(e) => onUpdateSettings({ notificationsEnabled: e.target.checked })}
          />
        </label>

        <div className="cap-grid">
          <div className="cap-row">
            <span>Notification Permission</span>
            <span className={`badge ${capabilities.notificationsGranted ? 'badge-ok' : 'badge-warn'}`}>
              {capabilities.notificationsGranted ? 'Granted' : 'Not Granted'}
            </span>
          </div>
          {capabilities.supportsExactAlarms && (
            <div className="cap-row">
              <span>Exact Alarm Permission</span>
              <span className={`badge ${capabilities.exactAlarmGranted ? 'badge-ok' : 'badge-warn'}`}>
                {capabilities.exactAlarmGranted ? 'Granted' : 'Inexact Fallback'}
              </span>
            </div>
          )}
          {capabilities.batteryOptimizationExempt !== null && (
            <div className="cap-row">
              <span>Battery Optimization</span>
              <span className={`badge ${capabilities.batteryOptimizationExempt ? 'badge-ok' : 'badge-warn'}`}>
                {capabilities.batteryOptimizationExempt ? 'Unrestricted' : 'Optimized'}
              </span>
            </div>
          )}
        </div>

        <div className="inline-actions">
          <button type="button" className="btn btn-primary" onClick={onRequestPermissions}>
            <Shield size={15} aria-hidden="true" />
            <span>Grant / Refresh Permissions</span>
          </button>
          <button type="button" className="btn btn-secondary" onClick={onOpenBackgroundSheet}>
            <Info size={15} aria-hidden="true" />
            <span>Force-Stop &amp; Background Guide</span>
          </button>
        </div>
      </section>
    </div>
  );
}
