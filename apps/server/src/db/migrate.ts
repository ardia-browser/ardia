import { readdir, readFile } from "node:fs/promises";
import { fileURLToPath } from "node:url";
import { loadConfig } from "../config.ts";
import { createPostgresDatabase, type SqlRunner } from "./client.ts";

export const MIGRATIONS_DIR = fileURLToPath(new URL("../../migrations/", import.meta.url));
const MIGRATION_LOCK = 7_494_102;

export async function listMigrations(dir = MIGRATIONS_DIR): Promise<{ name: string; sql: string }[]> {
  const names = (await readdir(dir)).filter((name) => /^\d{4}_[a-z0-9_]+\.sql$/.test(name)).sort();
  return Promise.all(
    names.map(async (name) => ({
      name,
      sql: await readFile(`${dir}${name}`, "utf8"),
    })),
  );
}

export async function runMigrations(sql: SqlRunner, dir = MIGRATIONS_DIR): Promise<string[]> {
  if (sql.dedicated) return sql.dedicated((session) => applyMigrations(session, dir));
  return applyMigrations(sql, dir);
}

async function applyMigrations(sql: SqlRunner, dir: string): Promise<string[]> {
  const files = await listMigrations(dir);
  const applied: string[] = [];
  await sql.query("SELECT pg_advisory_lock($1)", [MIGRATION_LOCK]);
  try {
    await sql.exec(
      "CREATE TABLE IF NOT EXISTS ardia_server_migrations (name text PRIMARY KEY, applied_at timestamptz NOT NULL DEFAULT now())",
    );
    const existing = await sql.query<{ name: string }>("SELECT name FROM ardia_server_migrations");
    const done = new Set(existing.rows.map((row) => row.name));
    for (const file of files) {
      if (done.has(file.name)) continue;
      await sql.exec("BEGIN");
      try {
        await sql.exec(file.sql);
        await sql.query("INSERT INTO ardia_server_migrations (name) VALUES ($1)", [file.name]);
        await sql.exec("COMMIT");
        applied.push(file.name);
      } catch (error) {
        await sql.exec("ROLLBACK").catch(() => undefined);
        throw new Error(
          `migration ${file.name} failed: ${error instanceof Error ? error.message : String(error)}`,
        );
      }
    }
  } finally {
    await sql.query("SELECT pg_advisory_unlock($1)", [MIGRATION_LOCK]);
  }
  return applied;
}

if (import.meta.main) {
  const url = loadConfig().databaseUrl;
  if (!url) {
    console.error("DATABASE_URL or PGHOST is required");
    process.exit(1);
  }
  const handle = createPostgresDatabase(url);
  try {
    const applied = await runMigrations(handle.sql);
    console.log(applied.length ? `applied: ${applied.join(", ")}` : "migrations up to date");
  } finally {
    await handle.close();
  }
}
