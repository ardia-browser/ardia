import { expect, test } from "bun:test";
import { mkdirSync, writeFileSync } from "node:fs";
import path from "node:path";
import "./libc-loaded.ts";
import { announcePath } from "../src/browse/daemon/announce.ts";
import { parseConfig } from "../src/browse/daemon/config.ts";
import { Daemon } from "../src/browse/daemon/server.ts";
import { controlFilePath, DEVTOOLS_ENDPOINT_METHOD, fromControl } from "../src/browse/endpoint.ts";
import { closeFd } from "../src/browse/paths.ts";
import { heldControlGrant, releaseControlGrants, resetControlPool } from "../src/browse/state/apptabs.ts";
import { dumps } from "../src/json.ts";
import { FakeArdia, until } from "./fake-ardia.ts";
import { FakeBrowser } from "./m3/core-helpers.ts";
import { config, quietWatchdog, scratch } from "./m3/daemon-helpers.ts";

test("an idle daemon gives its control connection back and asks again when it reconnects", async () => {
  const found = scratch();
  const file = controlFilePath(found.root);
  mkdirSync(path.dirname(file), { recursive: true, mode: 0o700 });
  writeFileSync(file, JSON.stringify({ port: 9222, browser: "/devtools/browser/abc-123", pid: process.pid, generation: 3 }), { mode: 0o600 });
  const socketFile = announcePath(file);
  const ardia = new FakeArdia(socketFile);
  ardia.replies.set(DEVTOOLS_ENDPOINT_METHOD, () => ({ port: 9222, token: "a".repeat(43), generation: 3 }));
  await ardia.start();
  const daemon = quietWatchdog(new Daemon(parseConfig(dumps(config(found.data, "idle"), "spaced"))));
  try {
    daemon.state.endpoint = await fromControl(file, null);
    daemon.state.browser = new FakeBrowser() as never;
    daemon.last = 100;
    expect(heldControlGrant(socketFile, null, DEVTOOLS_ENDPOINT_METHOD)).toBe(true);

    await daemon.idleTick(daemon.last + daemon.connectedIdle + 1);
    expect(daemon.state.browser).toBeNull();
    expect(heldControlGrant(socketFile, null, DEVTOOLS_ENDPOINT_METHOD), "the idle daemon still holds its control connection").toBe(false);
    await until(() => ardia.sockets.size === 0);

    await fromControl(file, null);
    expect(ardia.of(DEVTOOLS_ENDPOINT_METHOD).length).toBe(2);
    expect(heldControlGrant(socketFile, null, DEVTOOLS_ENDPOINT_METHOD)).toBe(true);
  } finally {
    releaseControlGrants();
    resetControlPool();
    await ardia.stop();
    closeFd(daemon.lockFd);
    closeFd(daemon.dirFd);
    found.done();
  }
});
