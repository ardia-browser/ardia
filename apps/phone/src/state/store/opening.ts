import type { ClosableDatabase, SqlDatabase, SqlValue } from "../../lib/sqlDatabase.ts";
import { migrate } from "./schema.ts";

export type StoreFiles = {
  open(): ClosableDatabase;
  prepare?(db: SqlDatabase): void;
  openMemory(): SqlDatabase;
  setAside(stamp: string): boolean;
};

export type StoreHealth = "durable" | "recovered" | "newer" | "unreadable";

export type OpenedStore = { db: SqlDatabase; health: StoreHealth; migrated?: boolean; quarantined?: boolean };

const CORRUPT = /file is not a database|database disk image is malformed|SQLITE_(CORRUPT|NOTADB)/i;

export const isCorruption = (error: unknown) => CORRUPT.test(error instanceof Error ? `${error.message} ${String(error.cause ?? "")}` : String(error));

const CARRIED_TABLES = ["preferences", "tabs", "tab_state"] as const;

type Probe = { db: ClosableDatabase; refused: true } | { db: ClosableDatabase; refused: false; migrated: boolean } | { failure: unknown };

function probe(files: StoreFiles): Probe {
  let db: ClosableDatabase | null = null;
  try {
    db = files.open();
    const opened = db;
    const migration = migrate(opened, () => files.prepare?.(opened));
    if ("refused" in migration) return { db, refused: true };
    db.first("SELECT count(*) AS count FROM tabs");
    return { db, refused: false, migrated: migration.from > 0 && migration.from < migration.to };
  } catch (failure) {
    try {
      db?.close();
    } catch {
      return { failure };
    }
    return { failure };
  }
}

function columns(db: SqlDatabase, table: string) {
  return db.all<{ name: string }>(`PRAGMA table_info(${table})`).map((column) => column.name);
}

export function carryForward(saved: SqlDatabase, memory: SqlDatabase) {
  for (const table of CARRIED_TABLES) {
    try {
      const shared = columns(saved, table).filter((name) => columns(memory, table).includes(name));
      if (!shared.length) continue;
      const list = shared.map((name) => `"${name.replaceAll('"', '""')}"`).join(", ");
      const marks = shared.map(() => "?").join(", ");
      const rows = saved.all<Record<string, SqlValue>>(`SELECT ${list} FROM ${table}`);
      memory.transaction(() => {
        for (const row of rows) memory.run(`INSERT OR REPLACE INTO ${table} (${list}) VALUES (${marks})`, shared.map((name) => row[name] ?? null));
      });
    } catch {
      continue;
    }
  }
}

function inMemory(files: StoreFiles, health: StoreHealth, saved?: SqlDatabase): OpenedStore {
  const db = files.openMemory();
  migrate(db);
  if (saved) carryForward(saved, db);
  return { db, health };
}

export function openStore(files: StoreFiles, now: () => number = Date.now): OpenedStore {
  const first = probe(files);
  if ("db" in first) {
    if (!first.refused) return { db: first.db, health: "durable", migrated: first.migrated };
    const opened = inMemory(files, "newer", first.db);
    first.db.close();
    return opened;
  }
  if (!isCorruption(first.failure)) return inMemory(files, "unreadable");
  let setAside = false;
  try {
    setAside = files.setAside(String(now()));
  } catch {
    setAside = false;
  }
  if (!setAside) return inMemory(files, "unreadable");
  const second = probe(files);
  if ("db" in second && !second.refused) return { db: second.db, health: "recovered", quarantined: true };
  if ("db" in second) second.db.close();
  return { ...inMemory(files, "unreadable"), quarantined: true };
}

export const STORE_HEALTH_WORDS: Record<Exclude<StoreHealth, "durable">, string> = {
  recovered: "Ardia couldn't read your saved tabs and started fresh. A copy was kept.",
  newer: "Your tabs were saved by a newer Ardia. Update Ardia to keep changes.",
  unreadable: "Ardia couldn't open your saved tabs. Changes this time won't be kept.",
};
