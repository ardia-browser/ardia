import assert from "node:assert/strict";
import { test } from "node:test";

import { backdropOf, hex, middle, profileLook } from "../src/backdrop.ts";
import { addMachine, helperPort, networkOrigins, privateAddress, readDescriptor, savedMachines, tailnetOrigins } from "../src/machines.ts";
import type { Machine } from "../src/machines.ts";
import { opaque, over, pageColor } from "../src/theme.ts";

const MINE: Machine = { id: "env-1", label: "Mac", origin: "http://127.0.0.1:3773", kind: "local" };
const COLORS = { dark: true, tokens: { background: "#20202080", border: "#ffffff80", accent: "#4a78d8" } };

test("translucent colors are flattened onto the card for the page", () => {
  assert.equal(over("#ffffff80", "#000000"), "#808080");
  assert.equal(over("not a color", "#000000"), "not a color");
  const { tokens } = opaque(COLORS, "plum");
  assert.ok(Object.values(tokens).every((color) => /^#[0-9a-f]{6}$/.test(color)));
  assert.equal(tokens.accent, "#4a78d8");
});

test("the page takes the space's tint, or the host's own page color when it sends one", () => {
  const [red, green, blue] = [1, 3, 5].map((at) => parseInt(pageColor(COLORS, "plum").slice(at, at + 2), 16));
  assert.ok(red > green && red > blue && red < 64);
  assert.equal(pageColor(COLORS, "custom"), pageColor(COLORS, "neutral"));
  assert.equal(pageColor({ dark: true, tokens: { ...COLORS.tokens, page: "#2b2527" } }, "plum"), "#2b2527");
  assert.equal(pageColor({ dark: false, tokens: { background: "#ffffffb3" } }, "neutral"), "#ffffff");
});

test("discovery keeps online tailnet peers and private neighbours only", () => {
  const peer = (Online: boolean, name: string) => ({ Online, DNSName: `${name}.example.ts.net.`, TailscaleIPs: ["fd7a::1", "100.64.0.2"] });
  assert.deepEqual(tailnetOrigins(JSON.stringify({ BackendState: "Running", Peer: { a: peer(true, "desk"), b: peer(false, "off") } })), [
    "http://100.64.0.2:3773",
    "https://desk.example.ts.net",
  ]);
  assert.deepEqual(tailnetOrigins("nope"), []);
  assert.deepEqual(networkOrigins("? (192.168.1.5) at aa\n? (8.8.8.8) at bb\n? (192.168.1.6) at (incomplete)\n? (192.168.1.255) at ff"), ["http://192.168.1.5:3773"]);
  assert.equal(privateAddress("172.32.0.1"), false);
});

test("descriptors are bounded and lose control and bidi characters", () => {
  assert.deepEqual(readDescriptor('{"environmentId":"a-1","label":"Mac\\u202e\\u0007 desk"}'), { id: "a-1", label: "Mac desk" });
  for (const body of [undefined, "", "[]", '{"environmentId":"a b"}', "x".repeat(70000)]) assert.equal(readDescriptor(body), null);
});

test("one machine reached two ways is listed once by its nearest route", () => {
  const far: Machine = { ...MINE, origin: "http://100.64.0.2:3773", kind: "tailnet" };
  assert.deepEqual(addMachine(addMachine([], far), MINE), [MINE]);
  assert.deepEqual(addMachine([MINE], far), [MINE]);
});

test("each machine keeps its own steady port", () => {
  assert.equal(helperPort("env-1"), helperPort("env-1"));
  assert.notEqual(helperPort("env-1"), helperPort("env-2"));
  assert.ok(helperPort("env-1") >= 37730 && helperPort("env-1") < 39730);
});

test("saved machines with a made-up kind or address are dropped", () => {
  const good = { ...MINE, sync: true };
  assert.deepEqual(savedMachines([MINE, { ...MINE, kind: "x" }, { ...MINE, origin: "file:///etc" }, { ...MINE, origin: "http://a b" }, null, 3]), [good]);
  assert.deepEqual(savedMachines("nope"), []);
});

test("the page's backdrop follows Ardia's own formula for the profile's gradient", () => {
  const stop = (r: number, g: number, b: number) => ({ color: { r, g, b, a: 1 } });
  const look = profileLook({ stops: [stop(0.9034, 0.3279, 0.4722), stop(0.4582, 0.4346, 0.7653), stop(0.6707, 0.5292, 0.5657)], intensity: 0.22105, grain: 0.92, texture: "grain", translucency: 1, angle: 128 })!;
  const none = { color: [0, 0, 0] as [number, number, number], alpha: 0 };
  const bare = backdropOf(look, true, none);
  const near = (color: string, want: string) => [1, 3, 5].every((at) => Math.abs(parseInt(color.slice(at, at + 2), 16) - parseInt(want.slice(at, at + 2), 16)) <= 3);
  assert.equal(bare.colors.length, 160);
  assert.ok(near(bare.colors[4 * 16], "#573741"), bare.colors[4 * 16]);
  assert.ok(near(bare.colors.at(-1)!, "#4c4145"), bare.colors.at(-1));
  assert.ok(near(middle(backdropOf(look, true, { color: [0x12 / 255, 0x12 / 255, 0x12 / 255], alpha: 0.5 })), "#30282b"));
  assert.equal(hex([2, -1, 0.5]), "#ff0080");
  for (const bad of [null, {}, { stops: [] }, { stops: [{ color: { r: "url(x)" } }] }]) assert.equal(profileLook(bad), null);
});

test("a theme carries plain colors for the page, and a profile without a gradient still gets its tint", () => {
  const theme = opaque(COLORS, "plum");
  assert.ok(theme.backdrop!.colors.every((color) => /^#[0-9a-f]{6}$/.test(color)));
  assert.equal(theme.tokens.background, middle(theme.backdrop!));
  assert.equal(opaque(COLORS, "neutral").backdrop, undefined);
});
