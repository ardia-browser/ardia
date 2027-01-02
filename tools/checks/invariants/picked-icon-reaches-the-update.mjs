import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, production, read, rust } from "../../../scripts/lib/gpui-source.mjs";

const bodyOf = (path, name) => functionBody(production(read(`${app}/${path}`)), name) ?? assert.fail(`${path} has no function ${name}: name the one that does its work now`);

const inOrder = (body, steps, why) => {
  const found = steps.map((step) => body.search(step));
  assert.ok(found.every((at, index) => at >= 0 && (index === 0 || at > found[index - 1])), why);
};

test("a quit puts the picked icon on the update it is about to install", () => {
  inOrder(
    bodyOf("boot/shutdown.rs", "drain_profile_writers_by"),
    [/let app_icon = crate::app_icon_choice::unfinished_saves\(\);/, /\.name\("ardia-drain"\.into\(\)\)/, /persist_and_stop_by\([^;]*\bapp_icon\b/],
    "the waiting update is known only on the main thread, so the quit asks before it starts the drain thread",
  );
  assert.match(bodyOf("boot/shutdown.rs", "persist_and_stop_by"), /during\(Step::AppIcon, \|\| app_icon_saved_by\(deadline\)\)/, "the quit waits for the copy");
  inOrder(
    bodyOf("app_icon_choice/macos/update.rs", "unfinished_saves"),
    [/changes_the_bundle\(\)/, /crate::updater::installs_at_quit/, /\bstarted\(/],
    "a scratch copy never writes to an update, and the build is read before the copy gets its own thread",
  );
});

test("the update gets the latest pick, even one still waiting for its writer", () => {
  assert.match(bodyOf("app_icon_choice/macos/update.rs", "copy_to_update"), /\.carry_latest_to\(&update, shown\)/);
  inOrder(bodyOf("bundle_icon/carry.rs", "carry_latest_to"), [/self\.sync_now\(self\.ticket\(None\), shown\)/, /!synced\.ok/, /\.clear_copied_icon\(/, /return None;/, /self\.carry_to\(update\)/], "a pick made just before the quit is written before it is copied, and if that fails the old one isn't copied in its place");
});

test("only Ardia's own icon is copied, and only beside the signed contents", () => {
  inOrder(
    bodyOf("bundle_icon/carry.rs", "carry_to"),
    [/Disk::Ours\(id\)/, /\.clear_copied_icon\(/, /return None;/, /\.remember\(/, /\.copy_icon\(/],
    "an update that waited loses a pick the user has dropped, and the icon is recorded before it is copied, or a quit cut short leaves one the next launch takes for the user's",
  );
  const callers = (name) => rust(app).filter((path) => new RegExp(`(?<!fn )\\b${name}\\(`).test(production(read(path))));
  assert.deepEqual(callers("copy_icon"), [`${app}/bundle_icon/carry.rs`]);
  assert.deepEqual(callers("copy_custom_icon"), [`${app}/app_icon_choice/macos/bundle.rs`]);
  const copy = bodyOf("bundle_icon/macos.rs", "copy_custom_icon");
  inOrder(copy, [/set_custom_icon_flag\(to\)\?;/, /copy_file_at\(/], "a flag without its icon is repaired at launch, but an icon without its flag looks finished and stays hidden");
  assert.match(copy, /copy_file_at\(&icon, &bundle, CUSTOM_ICON_FILE, /, "code signing leaves out this one file at the top of the app; any other breaks the signature");
});
