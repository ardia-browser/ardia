import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, production, read, rust } from "../../../scripts/lib/gpui-source.mjs";

const source = (path) => production(read(path));
const linux = "third_party/gpui/gpui_linux/src/linux";
const inOrder = (body, steps) => {
  const at = steps.map((step) => body.indexOf(step));
  assert.ok(at.every((index, i) => index >= 0 && (i === 0 || index > at[i - 1])), `${steps.join(" -> ")}: ${at}`);
};

test("the GPU driver loads on its own thread before the profile does, and after the last change to the environment", () => {
  const start = functionBody(source(`${app}/hosted_desktop/mod.rs`), "start");
  inOrder(start, ["prepare_environment(&config)", "app.prepare_graphics()", "prepare_profile(&config)"]);
  const writers = ["crates", "third_party/gpui"].flatMap((folder) => rust(folder))
    .filter((path) => !/\/tests?(?:\/|\.rs$)|_tests\.rs$/.test(path) && /\benv::(?:set|remove)_var\(/.test(source(path)));
  assert.deepEqual(writers.sort(), [`${app}/boot.rs`, `${linux}/wayland/client.rs`], "getenv in a GPU driver races these calls: make them before prepare_graphics");
  const boot = source(`${app}/boot.rs`);
  const calls = (code) => [...code.matchAll(/\benv::set_var\(/g)].length;
  assert.equal(calls(boot), calls(functionBody(boot, "prepare_environment")));
});

test("the first Linux window takes the GPU that was loaded early", () => {
  for (const display of ["x11", "wayland"]) {
    const client = source(`${linux}/${display}/client.rs`);
    inOrder(functionBody(client, "prepare_graphics"), ["early_gpu.is_none()", "gpu_context.borrow().is_none()", "EarlyGpu::start("]);
    inOrder(client, ["let early_gpu = state.early_gpu.take();", "state.gpu_context.clone(),\n            early_gpu,"]);
    assert.match(source(`${linux}/${display}/window.rs`), /WgpuRenderer::new\(\s*gpu_context,\s*early_gpu,/);
  }
});
