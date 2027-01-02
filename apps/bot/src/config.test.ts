import assert from "node:assert/strict";
import test from "node:test";
import { loadConfig } from "./config.ts";

test("loadConfig preserves raw OTEL header values when percent-decoding fails", () => {
  const cfg = loadConfig({
    OTEL_EXPORTER_OTLP_HEADERS: "authorization=Bearer%20tok,x-raw=100%done,x-bad=%E0%A4%A",
  });
  assert.deepEqual(cfg.otelHeaders, {
    authorization: "Bearer tok",
    "x-raw": "100%done",
    "x-bad": "%E0%A4%A",
  });
});
