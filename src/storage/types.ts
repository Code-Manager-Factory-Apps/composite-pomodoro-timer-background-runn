/** Shared contract for the four storage tiers. Tier 1 is the only active tier. */
export type StorageTier = 1 | 2 | 3 | 4;

export type JsonPrimitive = string | number | boolean | null;
export type JsonValue = JsonPrimitive | JsonValue[] | { [key: string]: JsonValue };
export type JsonObject = { [key: string]: JsonValue };

export interface TimerSnapshot extends JsonObject {
  revision: number;
}

export interface SettingsRecord extends JsonObject {}
export interface HistoryEntry extends JsonObject {}

export interface StorageAdapter {
  readonly tier: StorageTier;
  readonly name: string;
  getSnapshot(): Promise<TimerSnapshot | null>;
  /** Save only if the stored revision equals expectedRevision. */
  saveSnapshot(snapshot: TimerSnapshot, expectedRevision: number | null): Promise<TimerSnapshot>;
  clearSnapshot(expectedRevision: number | null): Promise<void>;
  getSettings(): Promise<SettingsRecord>;
  saveSettings(settings: SettingsRecord): Promise<SettingsRecord>;
  getHistory(): Promise<HistoryEntry[]>;
  appendHistory(entries: HistoryEntry[]): Promise<HistoryEntry[]>;
  replaceHistory(entries: HistoryEntry[]): Promise<HistoryEntry[]>;
}

export class RevisionConflictError extends Error {
  readonly expectedRevision: number | null;
  readonly actualRevision: number | null;

  constructor(expectedRevision: number | null, actualRevision: number | null) {
    super(`Snapshot revision changed (expected ${String(expectedRevision)}, found ${String(actualRevision)}).`);
    this.name = 'RevisionConflictError';
    this.expectedRevision = expectedRevision;
    this.actualRevision = actualRevision;
  }
}

export class StorageValidationError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'StorageValidationError';
  }
}
