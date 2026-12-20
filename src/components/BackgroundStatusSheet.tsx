import { ShieldAlert, ShieldCheck, RefreshCw, X, Bell, AlarmClock, BatteryCharging } from 'lucide-react';
import type { BackgroundCapabilities } from '../hooks/useBackgroundTimer.ts';

interface BackgroundStatusSheetProps {
  open: boolean;
  capabilities: BackgroundCapabilities;
  onClose: () => void;
  onRequestPermissions: () => void;
}

export function BackgroundStatusSheet({
  open,
  capabilities,
  onClose,
  onRequestPermissions,
}: BackgroundStatusSheetProps) {
  if (!open) return null;

  return (
    <div className="sheet-backdrop" role="presentation" onClick={onClose}>
      <section
        className="sheet-panel"
        role="dialog"
        aria-modal="true"
        aria-label="Background Running & Platform Behavior"
        onClick={(e) => e.stopPropagation()}
      >
        <header className="sheet-header">
          <div className="sheet-title-wrap">
            {capabilities.notificationsGranted ? (
              <ShieldCheck size={20} className="icon-ok" aria-hidden="true" />
            ) : (
              <ShieldAlert size={20} className="icon-warn" aria-hidden="true" />
            )}
            <h2>Background Reliability ({capabilities.platform})</h2>
          </div>
          <button type="button" className="icon-btn" onClick={onClose} aria-label="Close">
            <X size={18} />
          </button>
        </header>

        <p className="sheet-note">{capabilities.statusNote}</p>

        <div className="cap-grid">
          <div className="cap-row">
            <span className="cap-label">
              <Bell size={16} aria-hidden="true" />
              Notifications
            </span>
            <span className={`badge ${capabilities.notificationsGranted ? 'badge-ok' : 'badge-warn'}`}>
              {capabilities.notificationsGranted ? 'Granted' : 'Needs Permission'}
            </span>
          </div>

          {capabilities.supportsExactAlarms && (
            <div className="cap-row">
              <span className="cap-label">
                <AlarmClock size={16} aria-hidden="true" />
                Exact Alarms
              </span>
              <span className={`badge ${capabilities.exactAlarmGranted ? 'badge-ok' : 'badge-warn'}`}>
                {capabilities.exactAlarmGranted ? 'Granted' : 'Fallback Mode'}
              </span>
            </div>
          )}

          {capabilities.batteryOptimizationExempt !== null && (
            <div className="cap-row">
              <span className="cap-label">
                <BatteryCharging size={16} aria-hidden="true" />
                Battery Optimization
              </span>
              <span className={`badge ${capabilities.batteryOptimizationExempt ? 'badge-ok' : 'badge-warn'}`}>
                {capabilities.batteryOptimizationExempt ? 'Unrestricted' : 'Restricted'}
              </span>
            </div>
          )}
        </div>

        <div className="sheet-actions">
          <button type="button" className="btn btn-primary" onClick={onRequestPermissions}>
            <RefreshCw size={16} aria-hidden="true" />
            <span>Request / Refresh Permissions</span>
          </button>
        </div>

        <div className="force-stop-box">
          <h3>What happens if the app is closed or Force-Stopped?</h3>
          <ul>
            <li>
              <strong>Swipe away from Recents / App Switcher:</strong> Supported. Scheduled wall-clock alarms and
              20-20-20 alerts still fire on time, and reopening the app restores the exact elapsed state.
            </li>
            <li>
              <strong>Screen Lock &amp; Reboot:</strong> The timer stores UTC wall-clock timestamps. Reopening
              immediately reconciles real elapsed time; pending alerts survive restarts.
            </li>
            <li>
              <strong>Android System &ldquo;Force Stop&rdquo; (App Info → Force Stop):</strong> Android strictly forbids
              any force-stopped app from running services, firing pending alarms, or receiving boot events until you
              manually open it again. While force-stopped, alerts cannot fire; as soon as you reopen the app, it
              computes the exact real elapsed time and shows where your session stands.
            </li>
            <li>
              <strong>iOS Notification Revocation:</strong> iOS suspends background processes after swipe-away and relies
              on pre-scheduled local notifications (up to 60 upcoming events). If Notifications are disabled in iOS
              Settings, alerts are silenced, though reopening still shows exact elapsed time.
            </li>
          </ul>
        </div>
      </section>
    </div>
  );
}
