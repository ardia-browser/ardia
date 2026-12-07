import { openDatabaseSync, type SQLiteDatabase } from "expo-sqlite";
import { system } from "@ardia/phone-native";
import type { ClosableDatabase, SqlDatabase, SqlValue } from "../lib/sqlDatabase";

export const SYNCED_COMMITS = "PRAGMA synchronous = FULL";

export const WAL_SAFE_COMMITS = "PRAGMA synchronous = NORMAL";

function bind(native: SQLiteDatabase): ClosableDatabase {
  const params = (values: readonly SqlValue[] | undefined) => (values ? [...values] : []);
  return {
    exec: (sql) => native.execSync(sql),
    run: (sql, values) => void native.runSync(sql, params(values)),
    all: <T>(sql: string, values?: readonly SqlValue[]) => native.getAllSync<T>(sql, params(values)),
    first: <T>(sql: string, values?: readonly SqlValue[]) => native.getFirstSync<T>(sql, params(values)),
    transaction: (work) => native.withTransactionSync(work),
    inTransaction: () => native.isInTransactionSync(),
    close: () => native.closeSync(),
  };
}

export function openSqlDatabase(name: string): ClosableDatabase {
  const native = openDatabaseSync(name, { useNewConnection: true }, system.databaseDirectory() ?? undefined);
  try {
    native.execSync("PRAGMA journal_mode = WAL");
    native.execSync(SYNCED_COMMITS);
  } catch (error) {
    native.closeSync();
    throw error;
  }
  return bind(native);
}

export const setAsideDatabase = (name: string, stamp: string): boolean => system.setAsideDatabase(name, stamp);

export const openMemoryDatabase = (): SqlDatabase => bind(openDatabaseSync(":memory:"));
