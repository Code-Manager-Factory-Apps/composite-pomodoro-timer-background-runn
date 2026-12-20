import { createBackup, importBackup, parseBackup, serializeBackup } from './exportImport.ts';
import { Tier1LocalAdapter } from './tier1Local.ts';
import { RevisionConflictError, StorageValidationError } from './types.ts';

class TestStorage implements Storage {
  private readonly values = new Map<string, string>();
  get length(): number { return this.values.size; }
  clear(): void { this.values.clear(); }
  getItem(key: string): string | null { return this.values.get(key) ?? null; }
  key(index: number): string | null { return [...this.values.keys()][index] ?? null; }
  removeItem(key: string): void { this.values.delete(key); }
  setItem(key: string, value: string): void { this.values.set(key, String(value)); }
}

Object.defineProperty(globalThis, 'localStorage', { configurable: true, value: new TestStorage() });

function equal(actual: unknown, expected: unknown): void {
  if (JSON.stringify(actual) !== JSON.stringify(expected)) throw new Error(`Expected ${JSON.stringify(expected)}, got ${JSON.stringify(actual)}.`);
}

function throwsType(error: unknown, type: new (...args: never[]) => Error): void {
  if (!(error instanceof type)) throw new Error(`Expected ${type.name}; got ${String(error)}.`);
}

async function rejectsType(operation: () => Promise<unknown>, type: new (...args: never[]) => Error): Promise<void> {
  try { await operation(); } catch (error) { throwsType(error, type); return; }
  throw new Error(`Expected ${type.name}, but the operation resolved.`);
}

async function snapshotRoundTrip(): Promise<void> {
  localStorage.clear();
  const adapter = new Tier1LocalAdapter();
  const first = await adapter.saveSnapshot({ revision: 0, phase: 'focus', remainingMs: 120_000 }, null);
  equal(await adapter.getSnapshot(), first);
  const updated = await adapter.saveSnapshot({ revision: 1, phase: 'break', remainingMs: 60_000 }, 0);
  equal(updated.revision, 1);
  await rejectsType(() => adapter.saveSnapshot({ revision: 2 }, 0), RevisionConflictError);
}

async function settingsAndHistoryRoundTrip(): Promise<void> {
  localStorage.clear();
  const first = new Tier1LocalAdapter();
  await first.saveSettings({ focusMinutes: 25, autoAdvance: true });
  await first.appendHistory([{ kind: 'focus', endedAtMs: 1_700_000_000_000 }]);
  const second = new Tier1LocalAdapter();
  equal(await second.getSettings(), { focusMinutes: 25, autoAdvance: true });
  equal(await second.getHistory(), [{ kind: 'focus', endedAtMs: 1_700_000_000_000 }]);
}

async function backupRoundTrip(): Promise<void> {
  localStorage.clear();
  const source = new Tier1LocalAdapter();
  await source.saveSnapshot({ revision: 0, phase: 'focus', remainingMs: 900_000 }, null);
  await source.saveSettings({ focusMinutes: 15 });
  await source.replaceHistory([{ kind: 'focus', durationMs: 900_000 }]);
  const backup = await createBackup(source, new Date('2026-01-02T03:04:05.000Z'));
  const serialized = serializeBackup(backup);
  equal(parseBackup(serialized).schema, 'composite-pomodoro.backup');

  localStorage.clear();
  const target = new Tier1LocalAdapter();
  await importBackup(target, serialized);
  equal(await target.getSnapshot(), { revision: 0, phase: 'focus', remainingMs: 900_000 });
  equal(await target.getSettings(), { focusMinutes: 15 });
  equal(await target.getHistory(), [{ kind: 'focus', durationMs: 900_000 }]);
}

async function importRevisionSafety(): Promise<void> {
  localStorage.clear();
  const adapter = new Tier1LocalAdapter();
  await adapter.saveSnapshot({ revision: 0, value: 'local' }, null);
  const backup = {
    schema: 'composite-pomodoro.backup', version: 1, exportedAt: '2026-01-01T00:00:00.000Z',
    snapshot: { revision: 200, value: 'imported' }, settings: {}, history: [],
  } as const;
  await importBackup(adapter, backup);
  equal(await adapter.getSnapshot(), { revision: 1, value: 'imported' });
}

async function importClearsMissingSnapshot(): Promise<void> {
  localStorage.clear();
  const adapter = new Tier1LocalAdapter();
  await adapter.saveSnapshot({ revision: 0, value: 'existing' }, null);
  await importBackup(adapter, {
    schema: 'composite-pomodoro.backup', version: 1, exportedAt: '2026-01-01T00:00:00.000Z',
    snapshot: null, settings: {}, history: [],
  });
  equal(await adapter.getSnapshot(), null);
}

function importValidation(): void {
  const rejects = (operation: () => unknown): void => {
    try { operation(); } catch (error) { throwsType(error, StorageValidationError); return; }
    throw new Error('Expected invalid backup to be rejected.');
  };
  rejects(() => parseBackup('{'));
  rejects(() => parseBackup(' '.repeat(2 * 1024 * 1024 + 1)));
  rejects(() => parseBackup(JSON.stringify({ schema: 'other', version: 1 })));
  const base = { schema: 'composite-pomodoro.backup', version: 1, exportedAt: '2026-01-01T00:00:00.000Z', snapshot: null, settings: {}, history: [] };
  rejects(() => parseBackup(JSON.stringify({ ...base, surprise: true })));
  rejects(() => parseBackup('{"schema":"composite-pomodoro.backup","version":1,"exportedAt":"2026-01-01T00:00:00Z","snapshot":null,"settings":{"__proto__":{"polluted":true}},"history":[]}'));
}

const cases: Array<[string, () => void | Promise<void>]> = [
  ['snapshot persistence and revision safety', snapshotRoundTrip],
  ['settings and history persistence', settingsAndHistoryRoundTrip],
  ['portable JSON backup round-trip', backupRoundTrip],
  ['import revision safety', importRevisionSafety],
  ['import clears a missing snapshot', importClearsMissingSnapshot],
  ['malformed and unsafe backup rejection', importValidation],
];

for (const [name, run] of cases) {
  await run();
  console.log(`ok - ${name}`);
}
