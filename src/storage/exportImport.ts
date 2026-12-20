import { open, save } from '@tauri-apps/plugin-dialog';
import { readTextFile, writeTextFile } from '@tauri-apps/plugin-fs';
import { isTauri } from '@tauri-apps/api/core';
import { StorageValidationError, type HistoryEntry, type JsonValue, type SettingsRecord, type StorageAdapter, type TimerSnapshot } from './types.ts';

export const BACKUP_SCHEMA = 'composite-pomodoro.backup';
export const BACKUP_VERSION = 1;
export const MAX_BACKUP_BYTES = 2 * 1024 * 1024;

export interface PortableBackup {
  schema: typeof BACKUP_SCHEMA;
  version: typeof BACKUP_VERSION;
  exportedAt: string;
  snapshot: TimerSnapshot | null;
  settings: SettingsRecord;
  history: HistoryEntry[];
}

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function validateJson(value: unknown, depth = 0): value is JsonValue {
  if (depth > 32) return false;
  if (value === null || typeof value === 'string' || typeof value === 'boolean') return true;
  if (typeof value === 'number') return Number.isFinite(value);
  if (Array.isArray(value)) return value.length <= 10_000 && value.every((item) => validateJson(item, depth + 1));
  if (!isObject(value)) return false;
  return Object.entries(value).every(([key, item]) =>
    key.length <= 256 && !['__proto__', 'prototype', 'constructor'].includes(key) && validateJson(item, depth + 1));
}

function validateRecord(value: unknown, label: string): asserts value is Record<string, JsonValue> {
  if (!isObject(value) || !validateJson(value)) throw new StorageValidationError(`${label} must be a safe JSON object.`);
}

function validateBackup(value: unknown): PortableBackup {
  if (!isObject(value)) throw new StorageValidationError('Backup must be a JSON object.');
  const allowed = ['schema', 'version', 'exportedAt', 'snapshot', 'settings', 'history'];
  if (Object.keys(value).length !== allowed.length || Object.keys(value).some((key) => !allowed.includes(key))) {
    throw new StorageValidationError('Backup fields do not match the supported schema.');
  }
  if (value.schema !== BACKUP_SCHEMA || value.version !== BACKUP_VERSION) throw new StorageValidationError('Backup schema or version is unsupported.');
  if (typeof value.exportedAt !== 'string' || !Number.isFinite(Date.parse(value.exportedAt))) throw new StorageValidationError('Backup export timestamp is invalid.');
  if (value.snapshot !== null) {
    validateRecord(value.snapshot, 'Snapshot');
    if (!Number.isSafeInteger(value.snapshot.revision) || (value.snapshot.revision as number) < 0) throw new StorageValidationError('Snapshot revision is invalid.');
  }
  validateRecord(value.settings, 'Settings');
  if (!Array.isArray(value.history) || value.history.length > 10_000) throw new StorageValidationError('History has an invalid shape or size.');
  value.history.forEach((entry) => validateRecord(entry, 'History entry'));
  return value as unknown as PortableBackup;
}

export async function createBackup(adapter: StorageAdapter, now = new Date()): Promise<PortableBackup> {
  const [snapshot, settings, history] = await Promise.all([adapter.getSnapshot(), adapter.getSettings(), adapter.getHistory()]);
  const backup = validateBackup({ schema: BACKUP_SCHEMA, version: BACKUP_VERSION, exportedAt: now.toISOString(), snapshot, settings, history });
  const serialized = JSON.stringify(backup, null, 2);
  if (new TextEncoder().encode(serialized).byteLength > MAX_BACKUP_BYTES) throw new StorageValidationError('Backup exceeds the 2 MiB limit.');
  return backup;
}

export function serializeBackup(backup: PortableBackup): string {
  const safe = validateBackup(backup);
  const serialized = JSON.stringify(safe, null, 2);
  if (new TextEncoder().encode(serialized).byteLength > MAX_BACKUP_BYTES) throw new StorageValidationError('Backup exceeds the 2 MiB limit.');
  return serialized;
}

export function parseBackup(text: string): PortableBackup {
  if (typeof text !== 'string' || new TextEncoder().encode(text).byteLength > MAX_BACKUP_BYTES) throw new StorageValidationError('Backup is missing or exceeds the 2 MiB limit.');
  let value: unknown;
  try { value = JSON.parse(text) as unknown; } catch { throw new StorageValidationError('Backup is not valid JSON.'); }
  return validateBackup(value);
}

/** Import all portable fields. Snapshot revision is advanced against local state to avoid rollback. */
export async function importBackup(adapter: StorageAdapter, input: unknown): Promise<void> {
  const backup = typeof input === 'string' ? parseBackup(input) : validateBackup(input);
  const current = await adapter.getSnapshot();
  if (backup.snapshot !== null) {
    const snapshot = { ...backup.snapshot, revision: (current?.revision ?? -1) + 1 };
    await adapter.saveSnapshot(snapshot, current?.revision ?? null);
  } else await adapter.clearSnapshot(current?.revision ?? null);
  await adapter.saveSettings(backup.settings);
  await adapter.replaceHistory(backup.history);
}

/** Save through the native file picker in Tauri, or download a JSON file in a browser. */
export async function saveBackupFile(adapter: StorageAdapter, filename = 'composite-pomodoro-backup.json'): Promise<void> {
  const content = serializeBackup(await createBackup(adapter));
  if (isTauri()) {
    const path = await save({ defaultPath: filename, filters: [{ name: 'JSON backup', extensions: ['json'] }] });
    if (path) await writeTextFile(path, content);
    return;
  }
  const blob = new Blob([content], { type: 'application/json' });
  const url = URL.createObjectURL(blob);
  try {
    const link = document.createElement('a');
    link.href = url;
    link.download = filename;
    link.click();
  } finally { URL.revokeObjectURL(url); }
}

/** Use the native open picker in Tauri and import after validation. */
export async function loadBackupFile(adapter: StorageAdapter): Promise<boolean> {
  let content: string;
  if (isTauri()) {
    const path = await open({ multiple: false, filters: [{ name: 'JSON backup', extensions: ['json'] }] });
    if (typeof path !== 'string') return false;
    content = await readTextFile(path);
  } else {
    const file = await new Promise<File | null>((resolve) => {
      const input = document.createElement('input');
      input.type = 'file';
      input.accept = 'application/json,.json';
      input.onchange = () => resolve(input.files?.[0] ?? null);
      input.click();
    });
    if (!file) return false;
    if (file.size > MAX_BACKUP_BYTES) throw new StorageValidationError('Backup exceeds the 2 MiB limit.');
    content = await file.text();
  }
  await importBackup(adapter, content);
  return true;
}

/** Share Sheet where available, with local file export as the fallback. */
export async function shareBackup(adapter: StorageAdapter): Promise<void> {
  const content = serializeBackup(await createBackup(adapter));
  if (typeof navigator !== 'undefined' && navigator.share && typeof File !== 'undefined') {
    const file = new File([content], 'composite-pomodoro-backup.json', { type: 'application/json' });
    if (!navigator.canShare || navigator.canShare({ files: [file] })) {
      await navigator.share({ files: [file], title: 'Pomodoro timer backup' });
      return;
    }
  }
  await saveBackupFile(adapter);
}
