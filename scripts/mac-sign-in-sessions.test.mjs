import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("..", import.meta.url));
const read = (path) => readFileSync(join(root, path), "utf8");
const core = "engine/ardiacore/src/ardia/core";

function offered(plist) {
  const dict = plist.match(/<key>ASWebAuthenticationSessionWebBrowserSupportCapabilities<\/key>\s*<dict>([\s\S]*?)<\/dict>/)?.[1] ?? "";
  return [...dict.matchAll(/<key>(\w+)<\/key>\s*<true\/>/g)].map(([, key]) => key).sort();
}

function answered({ handler, lifetime, build }) {
  return /sessionHandler\s*=\s*handler;/.test(handler)
    && /beginHandlingWebAuthenticationSessionRequest:[\s\S]*StartWaitingAuthSessions\(\)/.test(handler)
    && /AuthSessionRequest::StartNewAuthSession\(request, profile\)/.test(handler)
    && /cancelWebAuthenticationSessionRequest:[\s\S]*AuthSessionRequest::CancelAuthSession\(request\)/.test(handler)
    && /NSApplicationDidFinishLaunchingNotification[\s\S]*?InstallAuthSessionHandler\(\);/.test(lifetime)
    && build.includes('"ac_auth_session.mm"') && build.includes('"AuthenticationServices.framework"');
}

const engine = { handler: read(`${core}/ac_auth_session.mm`), lifetime: read(`${core}/ac_lifetime.mm`), build: read(`${core}/BUILD.gn`) };

test("Ardia offers macOS sign-in windows only while the engine answers them", () => {
  assert.deepEqual(offered(read("crates/ardia-app/resources/Info.plist")), ["CallbackURLMatchingIsSupported", "EphemeralBrowserSessionIsSupported", "IsSupported"]);
  assert.ok(answered(engine), "macOS would send sign-ins to Ardia and nothing would answer them");
  assert.equal(answered({ ...engine, lifetime: engine.lifetime.replace("InstallAuthSessionHandler();", "") }), false);
  assert.equal(answered({ ...engine, build: engine.build.replace('"ac_auth_session.mm"', "") }), false);
});

test("a sign-in page never opens as an ordinary tab", () => {
  assert.match(read(`${core}/ac_seams.mm`), /TYPE_POPUP:\s*return StartingAuthSession\(\) \? "auth" : "popup";/);
  const bridge = read("crates/ardia-engine/src/macos/bridge.mm");
  const factory = bridge.slice(bridge.indexOf("- (ArdiaCoreWindow *)engineWindowForNewBrowserOfProfile:"));
  const body = factory.slice(0, factory.indexOf("\n}\n"));
  assert.ok(body.indexOf('[type isEqualToString:@"auth"]) return [ABPopupWindow windowForSignIn];') > 0);
  assert.ok(body.indexOf("windowForSignIn") < body.indexOf("gHost.new_window"), "the app's pop-up settings are never asked about a sign-in window");
});
