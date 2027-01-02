import assert from "node:assert/strict";
import { test } from "node:test";
import { validateReadOnlySql } from "./mcp-sql.ts";

test("accepts a SELECT inside parentheses however they are spaced", () => {
  const queries = ["(SELECT 1)", "( SELECT 1 )", "((SELECT 1))", "(\n  SELECT 1\n)\nUNION ALL\n(\n  SELECT 2\n)", "( -- first\n  SELECT 1)"];
  for (const sql of queries) {
    const res = validateReadOnlySql(sql);
    assert.ok(res.ok, `${sql}: ${res.ok ? "" : res.error}`);
    assert.equal(res.leadingKeyword, "SELECT");
  }
  for (const sql of ["( DROP TABLE telemetry.otel_logs )", "((INSERT INTO sandbox.x VALUES (1)))"]) assert.equal(validateReadOnlySql(sql).ok, false, sql);
});
