import { afterEach, expect, test } from "bun:test";
import { cmdRecord, type Recording } from "../../src/browse/capture/record.ts";
import { captureOf } from "../../src/browse/capture/store.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

test("record restart without a path leaves the running recording alone", async () => {
  const { ctx } = rig();
  const capture = captureOf(ctx.state);
  const recording = {
    cast: { page: { targetId: "TARGET" }, stop: async () => {} },
    process: { group: { child: { stdin: null }, closed: Promise.resolve(0) }, stderr: [], status: 0 },
    path: "first.webm",
    pump: Promise.resolve(),
    halt: new AbortController(),
  } as unknown as Recording;
  capture.recording = recording;
  const error = await cmdRecord(ctx, ["restart"]).catch((thrown: unknown) => thrown);
  expect(error).toBeInstanceOf(Usage);
  expect((error as Usage).message).toBe("Usage: ardia browse record restart <path.webm> [url]");
  expect(capture.recording === recording).toBe(true);
});
