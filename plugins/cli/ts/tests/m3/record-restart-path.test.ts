import { afterEach, expect, test } from "bun:test";
import fs from "node:fs";
import path from "node:path";
import { cmdRecord, type Recording } from "../../src/browse/capture/record.ts";
import { captureOf } from "../../src/browse/capture/store.ts";
import { Usage } from "../../src/browse/daemon-errors.ts";
import { cleanup, cleanups, rig, scratchDir } from "./capture-helpers.ts";

afterEach(cleanup);

function fakeRecording(): { recording: Recording; wasStopped: () => boolean } {
  let castStopped = false;
  let stdinEnded = false;
  const halt = new AbortController();
  const recording = {
    cast: {
      page: { targetId: "TARGET" },
      stop: async () => {
        castStopped = true;
      },
    },
    process: {
      group: {
        child: {
          stdin: {
            end: () => {
              stdinEnded = true;
            },
          },
        },
        closed: Promise.resolve(0),
      },
      stderr: [],
      status: 0,
    },
    path: "first.webm",
    pump: Promise.resolve(),
    halt,
  } as unknown as Recording;
  return { recording, wasStopped: () => castStopped || stdinEnded || halt.signal.aborted };
}

function stubFfmpeg(): void {
  const dir = scratchDir("ardia-d6-bin-");
  fs.writeFileSync(path.join(dir, "ffmpeg"), "#!/bin/sh\ncat >/dev/null\nexit 0\n", { mode: 0o755 });
  const saved = process.env["PATH"];
  process.env["PATH"] = `${dir}:/usr/bin:/bin`;
  cleanups.push(() => {
    if (saved === undefined) delete process.env["PATH"];
    else process.env["PATH"] = saved;
  });
}

function visible(method: string, params: Record<string, unknown>) {
  if (method === "Runtime.callFunctionOn" && String(params["functionDeclaration"]).includes("visibilityState")) {
    return { result: { type: "boolean", value: false } };
  }
  return undefined;
}

test("record restart without a path leaves the running recording intact and throws Usage", async () => {
  const { ctx } = rig();
  const capture = captureOf(ctx.state);
  const { recording, wasStopped } = fakeRecording();
  capture.recording = recording;
  ctx.state.leases.add("record");
  const error = await cmdRecord(ctx, ["restart"]).catch((thrown: unknown) => thrown);
  expect(error).toBeInstanceOf(Usage);
  expect((error as Usage).message).toBe("Usage: ardia browse record restart <path.webm> [url]");
  expect(capture.recording === recording).toBe(true);
  expect(ctx.state.leases.has("record")).toBe(true);
  expect(wasStopped()).toBe(false);
});

test("unknown record action leaves the running recording intact and throws Usage", async () => {
  const { ctx } = rig();
  const capture = captureOf(ctx.state);
  const { recording, wasStopped } = fakeRecording();
  capture.recording = recording;
  ctx.state.leases.add("record");
  const error = await cmdRecord(ctx, ["sideways"]).catch((thrown: unknown) => thrown);
  expect(error).toBeInstanceOf(Usage);
  expect((error as Usage).message).toBe("Unknown record action: sideways");
  expect(capture.recording === recording).toBe(true);
  expect(ctx.state.leases.has("record")).toBe(true);
  expect(wasStopped()).toBe(false);
});

test("record start without a path leaves the running recording intact and throws Usage", async () => {
  const { ctx } = rig();
  const capture = captureOf(ctx.state);
  const { recording, wasStopped } = fakeRecording();
  capture.recording = recording;
  ctx.state.leases.add("record");
  const error = await cmdRecord(ctx, ["start"]).catch((thrown: unknown) => thrown);
  expect(error).toBeInstanceOf(Usage);
  expect((error as Usage).message).toBe("Usage: ardia browse record start <path.webm> [url]");
  expect(capture.recording === recording).toBe(true);
  expect(ctx.state.leases.has("record")).toBe(true);
  expect(wasStopped()).toBe(false);
});

test("record restart with a path stops the previous recording and starts the new one", async () => {
  stubFfmpeg();
  const { ctx } = rig(visible);
  const capture = captureOf(ctx.state);
  const { recording, wasStopped } = fakeRecording();
  capture.recording = recording;
  ctx.state.leases.add("record");
  const started = await cmdRecord(ctx, ["restart", "second.webm"]);
  expect(wasStopped()).toBe(true);
  expect(started.text).toBe("✓ Recording started (second.webm)");
  expect(capture.recording !== null && capture.recording !== recording).toBe(true);
  expect(capture.recording?.path).toBe("second.webm");
  expect(ctx.state.leases.has("record")).toBe(true);
  const saved = await cmdRecord(ctx, ["stop"]);
  expect(saved.text).toBe("✓ Recording saved to second.webm");
  expect(capture.recording).toBeNull();
});
