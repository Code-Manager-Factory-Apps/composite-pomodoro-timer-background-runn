import { invoke, isTauri } from '@tauri-apps/api/core';
import {
  RevisionConflictError,
  StorageValidationError,
  type HistoryEntry,
  type JsonValue,
  type SettingsRecord,
  type StorageAdapter,
  type TimerSnapshot,
} from './types.ts';

const KEYS = {
  snapshot: 'composite-pomodoro.storage.snapshot.v1',
  settings: 'composite-pomodoro.storage.settings.v1',
  history: 'composite-pomodoro.storage.history.v1',
} as const;
const MAX_RECORD_BYTES = 512 * 1024;
const MAX_HISTORY_ENTRIES = 10_000;

function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function validateJson(value: unknown, depth = 0): value is JsonValue {
  if (depth > 32) return false;
  if (value === null || typeof value === 'string' || typeof value === 'boolean') return true;
  if (typeof value === 'number') return Number.isFinite(value);
  if (Array.isArray(value)) return value.length <= MAX_HISTORY_ENTRIES && value.every((item) => validateJson(item, depth + 1));
  if (!isObject(value)) return false;
  return Object.entries(value).every(([key, item]) => key.length <= 256 && !['__proto__', 'prototype', 'constructor'].includes(key) && validateJson(item, depth + 1));
}

function validateObject(value: unknown, label: string): asserts value is Record<string, JsonValue> {
  if (!isObject(value) || !validateJson(value)) throw new StorageValidationError(`${label} must be a finite JSON object.`);
  let encoded: string;
  try {
    encoded = JSON.stringify(value);
  } catch {
    throw new StorageValidationError(`${label} cannot be serialized.`);
  }
  if (new TextEncoder().encode(encoded).byteLength > MAX_RECORD_BYTES) {
    throw new StorageValidationError(`${label} exceeds the ${MAX_RECORD_BYTES} byte limit.`);
  }
}

function parseLocal<T>(key: string, fallback: T): T {
  if (typeof localStorage === 'undefined') return fallback;
  const raw = localStorage.getItem(key);
  if (!raw) return fallback;
  if (new TextEncoder().encode(raw).byteLength > MAX_RECORD_BYTES * 10) {
    throw new StorageValidationError(`Stored value ${key} is oversized.`);
  }
  try {
    return JSON.parse(raw) as T;
  } catch {
    throw new StorageValidationError(`Stored value ${key} is malformed.`);
  }
}

function writeLocal(key: string, value: unknown): void {
  if (typeof localStorage === 'undefined') throw new Error('Local storage is unavailable.');
  localStorage.setItem(key, JSON.stringify(value));
}

/** Local SQLite/checkpoint IPC on Tauri; localStorage in browser preview and tests. */
export class Tier1LocalAdapter implements StorageAdapter {
  readonly tier = 1 as const;
  readonly name = 'Tier 1 — Local';
  private writeQueue: Promise<void> = Promise.resolve();

  private async exclusive<T>(operation: () => Promise<T>): Promise<T> {
    const previous = this.writeQueue;
    let release = (): void => undefined;
    this.writeQueue = new Promise<void>((resolve) => { release = resolve; });
    await previous;
    try { return await operation(); } finally { release(); }
  }

  async getSnapshot(): Promise<TimerSnapshot | null> {
    const value = isTauri() ? await invoke<TimerSnapshot | null>('storage_get_snapshot') : parseLocal<TimerSnapshot | null>(KEYS.snapshot, null);
    if (value === null) return null;
    validateObject(value, 'Snapshot');
    if (!Number.isSafeInteger(value.revision) || value.revision < 0) throw new StorageValidationError('Snapshot revision is invalid.');
    return value as TimerSnapshot;
  }

  async saveSnapshot(snapshot: TimerSnapshot, expectedRevision: number | null): Promise<TimerSnapshot> {
    validateObject(snapshot, 'Snapshot');
    if (!Number.isSafeInteger(snapshot.revision) || snapshot.revision < 0) throw new StorageValidationError('Snapshot revision is invalid.');
    return this.exclusive(async () => {
      if (isTauri()) {
        return invoke<TimerSnapshot>('storage_save_snapshot', { snapshot, expectedRevision });
      }
      const current = await this.getSnapshot();
      const actualRevision = current?.revision ?? null;
      if (actualRevision !== expectedRevision) throw new RevisionConflictError(expectedRevision, actualRevision);
      if (snapshot.revision !== (actualRevision ?? -1) + 1) throw new StorageValidationError('Snapshot revision must increase by exactly one.');
      writeLocal(KEYS.snapshot, snapshot);
      return snapshot;
    });
  }

  async clearSnapshot(expectedRevision: number | null): Promise<void> {
    await this.exclusive(async () => {
      if (isTauri()) {
        await invoke<void>('storage_clear_snapshot', { expectedRevision });
        return;
      }
      const current = await this.getSnapshot();
      const actualRevision = current?.revision ?? null;
      if (actualRevision !== expectedRevision) throw new RevisionConflictError(expectedRevision, actualRevision);
      if (typeof localStorage === 'undefined') throw new Error('Local storage is unavailable.');
      localStorage.removeItem(KEYS.snapshot);
    });
  }

  async getSettings(): Promise<SettingsRecord> {
    const value = isTauri() ? await invoke<SettingsRecord>('storage_get_settings') : parseLocal<SettingsRecord>(KEYS.settings, {});
    validateObject(value, 'Settings');
    return value as SettingsRecord;
  }

  async saveSettings(settings: SettingsRecord): Promise<SettingsRecord> {
    validateObject(settings, 'Settings');
    if (isTauri()) return invoke<SettingsRecord>('storage_save_settings', { settings });
    writeLocal(KEYS.settings, settings);
    return settings;
  }

  async getHistory(): Promise<HistoryEntry[]> {
    const entries = isTauri() ? await invoke<HistoryEntry[]>('storage_get_history') : parseLocal<HistoryEntry[]>(KEYS.history, []);
    if (!Array.isArray(entries) || entries.length > MAX_HISTORY_ENTRIES) throw new StorageValidationError('History has an invalid shape or size.');
    entries.forEach((entry) => validateObject(entry, 'History entry'));
    return entries as HistoryEntry[];
  }

  async appendHistory(entries: HistoryEntry[]): Promise<HistoryEntry[]> {
    const existing = await this.getHistory();
    return this.replaceHistory([...existing, ...entries]);
  }

  async replaceHistory(entries: HistoryEntry[]): Promise<HistoryEntry[]> {
    if (!Array.isArray(entries) || entries.length > MAX_HISTORY_ENTRIES) throw new StorageValidationError('History has an invalid shape or size.');
    entries.forEach((entry) => validateObject(entry, 'History entry'));
    if (isTauri()) return invoke<HistoryEntry[]>('storage_replace_history', { entries });
    writeLocal(KEYS.history, entries);
    return entries;
  }
}
