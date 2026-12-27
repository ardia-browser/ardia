import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";

const withoutComments = (source) => source.replace(/<!--[\s\S]*?-->/g, "");
const xml = withoutComments(readFileSync(new URL("../../../../infra/telemetry/clickhouse/users.d/ardia.xml", import.meta.url), "utf8"));

const children = (source) => [...source.matchAll(/<([a-z0-9_]+)(?:\s[^<>]*?)?(?<!\/)>([\s\S]*?)<\/\1>/g)].map(([, name, body]) => ({ name, body: body.trim() }));
const child = (source, name) => children(source).find((entry) => entry.name === name)?.body;

const profiles = children(child(child(xml, "clickhouse"), "profiles"));

function liftable(profile) {
  const settings = children(profile.body).filter(({ name }) => name !== "constraints" && name !== "readonly");
  const constraints = new Map(children(child(profile.body, "constraints") ?? "").map(({ name, body }) => [name, body]));
  return settings
    .filter(({ body }) => /^\d+(\.\d+)?$/.test(body))
    .filter(({ name, body }) => {
      const constraint = constraints.get(name);
      if (!constraint) return true;
      if (constraint.includes("<readonly/>")) return false;
      const max = Number(child(constraint, "max") ?? Infinity);
      const min = Number(child(constraint, "min") ?? 0);
      return max > Number(body) || min < 1;
    })
    .map(({ name }) => name);
}

test("a query can't lift a limit its ClickHouse profile sets, 0 (no limit) included", () => {
  assert.deepEqual(profiles.map(({ name }) => name), ["reader", "sandbox"]);
  for (const profile of profiles) assert.deepEqual(liftable(profile), [], `${profile.name} can lift these limits`);
});

test("the check notices a missing, a loose and a zero constraint", () => {
  const limited = (constraints, value = "10") => liftable({ body: withoutComments(`<max_memory_usage>${value}</max_memory_usage>${constraints}`) });
  const between = (min, max) => `<constraints><max_memory_usage><min>${min}</min><max>${max}</max></max_memory_usage></constraints>`;
  assert.deepEqual(limited(""), ["max_memory_usage"]);
  assert.deepEqual(limited("", "\n  10\n"), ["max_memory_usage"]);
  assert.deepEqual(limited("", "180.0"), ["max_memory_usage"]);
  assert.deepEqual(liftable({ body: '<max_execution_time replace="replace">180</max_execution_time><s3_max_get_rps>10</s3_max_get_rps>' }), ["max_execution_time", "s3_max_get_rps"]);
  assert.deepEqual(limited(`<!-- ${between(1, 10)} -->`), ["max_memory_usage"]);
  assert.deepEqual(limited(between(1, 11)), ["max_memory_usage"]);
  assert.deepEqual(limited(between(0, 10)), ["max_memory_usage"]);
  assert.deepEqual(limited(between(1, 10)), []);
  assert.deepEqual(limited("<constraints><max_memory_usage><readonly/></max_memory_usage></constraints>"), []);
});
