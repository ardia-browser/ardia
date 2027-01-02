import assert from "node:assert/strict";
import { test } from "node:test";
import { app, files, functionBody, readCode } from "../../../scripts/lib/gpui-source.mjs";

const OPENS = /\bPipe::open\(\s*&?\s*[\w.]+\.pipe\(\)\s*,?\s*\)(?!\s*\.is_err\(\))/g;
const opens = (path, source) => [...source.matchAll(OPENS)].map(({ index }) => `${path}:${source.slice(0, index).split("\n").length}`);

test("tests connect to a running Windows control pipe once it is free, since a pipe is briefly busy between clients (#20469)", () => {
  for (const bad of ["Pipe::open(server.pipe()).unwrap()", "Pipe::open(server.pipe())?", 'Pipe::open(&server.pipe()).expect("a pipe")', "Pipe::open(\n    self.server.pipe(),\n)\n.unwrap()", "Pipe::open(server.pipe()).is_ok()"])
    assert.equal(opens("a.rs", bad).length, 1, bad);
  for (const good of ["open_when_free(server.pipe())", "Pipe::open(server.pipe()).is_err()", "Pipe::open(server.pipe())\n    .is_err()", "Pipe::open(&name).unwrap()"])
    assert.deepEqual(opens("a.rs", good), [], good);
  const sources = files(app, (path) => path.endsWith(".rs"));
  assert.ok(sources.includes(`${app}/ipc_pipe.rs`));
  assert.deepEqual(sources.flatMap((path) => opens(path, readCode(path))), [], "use open_when_free");
  assert.match(functionBody(readCode(`${app}/ipc_pipe.rs`), "open_when_free"), /eventually\([\s\S]*Pipe::open\(name\)[\s\S]*Some\(ERROR_PIPE_BUSY as i32\)/, "only a busy pipe is tried again");
});
