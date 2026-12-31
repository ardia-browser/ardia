import assert from "node:assert/strict";
import { test } from "node:test";
import { app, production, read } from "../../../scripts/lib/gpui-source.mjs";

test("Linux follows installed app title, Badging API and window lifetime (#18630)", () => {
  const host = read("engine/linux/src/ardia/linux/ac_linux_app_host.cc");
  assert.match(host, /OnTabChangedAt\([^{}]+\{\s*if \(change == TabChangeType::kAll\) \{\s*ReportAppBadge\(/);
  assert.match(host, /OnAppBadgeUpdated\([^{}]+\{[^}]*ReportAppBadge\(/);
  assert.match(host, /OnBrowserClosed\([^{}]+\{\s*if \([^{}]*TYPE_APP\) \{\s*Emit\("webApp\.badge"/);
  assert.match(host, /manager->SetDelegate\(std::make_unique<LauncherDelegate>/);
  assert.match(host, /GetAppDesktopShortcutFilename\(/);
  assert.match(host, /IsUrlInAppScope\(/);
});

test("installed app badges follow the tab unread settings even without a new title (#18630)", () => {
  assert.match(production(read(`${app}/events_pump.rs`)), /"webApp.badge"\s*=>\s*\{?\s*self\.launcher_badges\.update\(self, Some\(&service.payload\)\)/);
  assert.match(production(read(`${app}/coordinator/pump.rs`)), /fn service_is_metadata[\s\S]*?ServiceTopic::AppBadge[\s\S]*?\n\}/, "a badge never redraws the browser");
  assert.match(production(read(`${app}/coordinator/pump.rs`)), /Topics::SETTINGS[\s\S]*?coordinator\.launcher_badges\.update\(coordinator, None\)/);
});
