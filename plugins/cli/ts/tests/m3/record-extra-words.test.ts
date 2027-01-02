import { afterEach, expect, test } from "bun:test";
import { cmdRecord, type Recording } from "../../src/browse/capture/record.ts";
import { captureOf } from "../../src/browse/capture/store.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, rig } from "./capture-helpers.ts";

afterEach(cleanup);

function recordingTo(path: string): Recording {
  return {
    cast: { page: { targetId: "TARGET" }, stop: async () => {} },
    process: { group: { child: { stdin: { end: () => {} } }, closed: Promise.resolve(0) }, stderr: [], status: 0 },
    path,
    pump: Promise.resolve(),
    halt: new AbortController(),
  } as unknown as Recording;
}

test("record refuses words it would leave out and keeps the running recording", async () => {
  const { browser, ctx } = rig();
  const capture = captureOf(ctx.state);
  const recording = recordingTo("first.webm");
  capture.recording = recording;
  for (const [argv, usage] of [
    [["stop", "second.webm"], "Usage: ardia browse record stop"],
    [["start", "a.webm", "a.test", "b.test"], "Usage: ardia browse record start <path.webm> [url]"],
    [["restart", "a.webm", "a.test", "b.test"], "Usage: ardia browse record restart <path.webm> [url]"],
  ] as const) {
    const error = await cmdRecord(ctx, [...argv]).catch((thrown: unknown) => thrown);
    expect(error).toBeInstanceOf(Usage);
    expect((error as Usage).text).toBe(usage);
    expect(capture.recording === recording).toBe(true);
  }
  expect(browser.sent).toEqual([]);
  expect((await cmdRecord(ctx, ["stop"])).text).toBe("✓ Recording saved to first.webm");
});
