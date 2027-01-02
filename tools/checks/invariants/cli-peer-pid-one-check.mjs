import assert from "node:assert/strict";
import { test } from "node:test";
import { files, readCode, withoutComments } from "../../../scripts/lib/gpui-source.mjs";

const SRC = "plugins/cli/ts/src";
const BINDING = `${SRC}/libc.ts`;
const IDENTIFIES_A_DAEMON = `${SRC}/computer/daemon.ts`;

const strays = (code) => [...code.matchAll(/(?<![\w.])peerPid\s*\(/g)].filter(({ index }) => !/\bservedByPid\(\s*$/.test(code.slice(0, index))).length;

test("the ardia command compares a socket's peer pid only through servedByPid", () => {
  const sources = files(SRC, (path) => path.endsWith(".ts") && path !== BINDING && path !== IDENTIFIES_A_DAEMON);
  assert.ok(sources.some((path) => /\bservedByPid\(\s*peerPid\(/.test(readCode(path))), "servedByPid still checks a peer pid");
  assert.deepEqual(sources.filter((path) => strays(readCode(path)) > 0), []);
});

test("the check finds a direct comparison and passes the shared one", () => {
  const found = (code) => strays(withoutComments(code, "file.ts"));
  assert.equal(found("if (peerPid(fd) !== pid) throw new SocketUntrusted();"), 1);
  assert.equal(found("const peer = peerPid(fd); return peer === pid || peer === 0;"), 1);
  assert.equal(found("return servedByPid(peerPid(fd), pid);"), 0);
});
