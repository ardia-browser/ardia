import assert from "node:assert/strict";
import { test } from "node:test";
import { functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

test("Linux wgpu initialization tries hardware Vulkan before loading OpenGL/EGL", () => {
  const renderer = production(read("third_party/gpui/gpui_wgpu/src/wgpu_renderer.rs"));
  for (const name of ["new", "try_recover"]) {
    const fn = functionBody(renderer, name);
    assert.match(fn, /WgpuContext::new_with_surface\(/, `WgpuRenderer::${name} must initialize contexts through WgpuContext::new_with_surface`);
    assert.doesNotMatch(fn, /WgpuContext::instance\(/, `WgpuRenderer::${name} must not eagerly initialize GL alongside Vulkan`);
  }
  assert.doesNotMatch(functionBody(renderer, "recover"), /WgpuContext::instance\(/, "WgpuRenderer::recover must not eagerly initialize GL alongside Vulkan");
  const context = production(read("third_party/gpui/gpui_wgpu/src/wgpu_context.rs"));
  const newWithSurface = functionBody(context, "new_with_surface");
  assert.match(newWithSurface, /try_native_backend_attempts\(/);
  assert.match(newWithSurface, /drop\(surface\);\s*drop\(instance\);/, "a failed backend pass must destroy its surface before its instance");
  const selection = production(read("third_party/gpui/gpui_wgpu/src/fast/backend_selection.rs"));
  assert.match(
    functionBody(selection, "native_backend_attempts"),
    /backends:\s*crate::wgpu::Backends::VULKAN,\s*reject_software:\s*true,[\s\S]*Backends::GL/,
    "hardware Vulkan must run before loading OpenGL/EGL"
  );
});
