import { Tier1LocalAdapter } from './tier1Local.ts';
import type { StorageAdapter } from './types.ts';

/** Replace this factory at the composition boundary to opt into another tier. */
export function createStorageAdapter(): StorageAdapter {
  return new Tier1LocalAdapter();
}

export const storage = createStorageAdapter();
export { Tier1LocalAdapter } from './tier1Local.ts';
export { createBackup, importBackup, loadBackupFile, parseBackup, saveBackupFile, serializeBackup, shareBackup } from './exportImport.ts';
export { RevisionConflictError, StorageValidationError } from './types.ts';
export type { HistoryEntry, JsonObject, JsonValue, SettingsRecord, StorageAdapter, StorageTier, TimerSnapshot } from './types.ts';
