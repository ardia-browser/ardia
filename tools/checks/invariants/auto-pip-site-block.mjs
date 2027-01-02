import assert from "node:assert/strict";
import { test } from "node:test";
import { read } from "../../../scripts/lib/gpui-source.mjs";

const PATCH_NAME = "chromium-auto-pip-global-switch.patch";

function patchSection(patch, suffix) {
  const sections = patch.split(/^diff --git /m);
  const found = sections.find((section) => section.startsWith(`a/${suffix} b/${suffix}\n`));
  assert.ok(found, `${PATCH_NAME} must patch ${suffix}`);
  return found;
}

function cppFunction(source, signature) {
  const start = source.indexOf(signature);
  assert.ok(start >= 0, `missing ${signature}`);
  const open = source.indexOf("{", start);
  let depth = 0;
  for (let i = open; i < source.length; i++) {
    if (source[i] === "{") depth++;
    else if (source[i] === "}" && --depth === 0) return source.slice(start, i + 1);
  }
  throw new Error(`unclosed ${signature}`);
}

test("auto PiP domain block and hidden-page guard stay wired across all desktop platforms (#20731)", () => {
  assert.match(read("engine/patches/series"), new RegExp(`^chromium ${PATCH_NAME}$`, "m"));
  assert.ok(read("engine/windows/accepted-patches.txt").split("\n").includes(PATCH_NAME));

  const patch = read(`engine/patches/${PATCH_NAME}`);
  const helper = patchSection(patch, "chrome/browser/picture_in_picture/auto_picture_in_picture_tab_helper.cc");
  assert.match(
    helper,
    /GetCurrentContentSetting\(\) const \{[\s\S]*ardia::AutoPipBlockedForSite\(/,
    "GetCurrentContentSetting must enforce registrable-domain Auto PiP blocks",
  );

  const manager = patchSection(patch, "chrome/browser/picture_in_picture/picture_in_picture_window_manager.cc");
  const added = manager.split("\n").filter((line) => /^\+(?!\+\+ )/.test(line)).join("\n");
  assert.equal(
    (added.match(/ardia::BlockHiddenPictureInPicture\(/g) ?? []).length,
    2,
    "picture_in_picture_window_manager.cc must guard both document and video PiP entry points",
  );
  assert.match(manager, /GetChildWebContents\(\) == parent_web_contents \|\|\n\+      ardia::BlockHiddenPictureInPicture\(parent_web_contents\)\)/);
  assert.match(manager, /GetChildWebContents\(\) == web_contents \|\|\n\+                       ardia::BlockHiddenPictureInPicture\(web_contents\)\)\)/);

  const navigator = patchSection(patch, "chrome/browser/ui/navigator/browser_navigator.cc");
  assert.match(navigator, /^\+#include "chrome\/browser\/ardia\/ac_auto_pip\.h"  \/\/ nogncheck$/m);
  assert.match(
    navigator,
    /PictureInPictureWindowManager::IsChildWebContents\(\n-\s+params->source_contents\)\)\s*\{\n\+\s+params->source_contents\) \|\|\n\+\s+ardia::ShouldBlockHiddenPictureInPicture\(params->source_contents\)\) \{\n\s+params->browser = nullptr;\n\s+return nullptr;/,
    "browser_navigator.cc must reject blocked hidden Document PiP with non-consuming ShouldBlockHiddenPictureInPicture before creating a Browser",
  );
  assert.doesNotMatch(
    navigator,
    /ardia::BlockHiddenPictureInPicture\(/,
    "browser_navigator.cc must not consume the explicit-request marker before EnterDocumentPictureInPicture",
  );

  const autoPip = read("engine/chromium/src/chrome/browser/ardia/ac_auto_pip.cc");
  const hiddenCheck = cppFunction(autoPip, "bool HiddenPictureInPictureBlocked(");
  assert.match(
    hiddenCheck,
    /contents->GetVisibility\(\) == content::Visibility::VISIBLE/,
    "HiddenPictureInPictureBlocked must guard both HIDDEN and OCCLUDED tabs by allowing only VISIBLE",
  );
  assert.doesNotMatch(
    hiddenCheck,
    /contents->GetVisibility\(\) != content::Visibility::HIDDEN/,
    "HiddenPictureInPictureBlocked must not skip OCCLUDED tabs",
  );
  assert.match(
    cppFunction(autoPip, "bool ShouldBlockHiddenPictureInPicture("),
    /return HiddenPictureInPictureBlocked\(contents, false\);/,
  );
  assert.match(
    cppFunction(autoPip, "bool BlockHiddenPictureInPicture("),
    /return HiddenPictureInPictureBlocked\(contents, true\);/,
  );

  const siteSettings = read("engine/chromium/src/chrome/browser/ardia/ac_site_settings.cc");
  assert.match(siteSettings, /FindAutoPipBlocks\([\s\S]*?RegistrableDomainOf\(/);
  assert.match(cppFunction(siteSettings, "AC_PROFILE_CALL(ac_site_settings_get,"), /ardia::AutoPipBlockedForSite\(/);
  for (const fn of ["AC_PROFILE_CALL(ac_site_settings_set,", "AC_PROFILE_CALL(ac_site_settings_reset,"]) {
    const body = cppFunction(siteSettings, fn);
    assert.match(body, /ardia::SetSiteSetting\(/, `${fn} must route writes through ardia::SetSiteSetting`);
    assert.doesNotMatch(body, /SetContentSettingDefaultScope\(/, `${fn} must not bypass ardia::SetSiteSetting`);
  }

  const macChannel = cppFunction(
    read("engine/core/src/ardia/core/ac_page_channel.mm"),
    "PageChannel::EnterPictureInPictureForClick(",
  );
  assert.match(macChannel, /NotePictureInPictureRequest\(&GetWebContents\(\)\);[\s\S]*EnterPictureInPicture\(\);/);
  const macDoc = cppFunction(
    read("engine/core/src/ardia/core/ac_page_channel.mm"),
    "PageChannel::EnterPictureInPictureInDocument(",
  );
  assert.match(macDoc, /NotePictureInPictureRequest\(&GetWebContents\(\)\);[\s\S]*EnterPictureInPictureForUser\(/);

  const desktopTabCalls = read("engine/desktop/src/ardia/desktop/ac_desktop_tab_calls.cc");
  const enterPipStart = desktopTabCalls.indexOf('if (op == "enterPip") {');
  const enterPip = desktopTabCalls.slice(enterPipStart, desktopTabCalls.indexOf('if (op == "exitPictureInPicture") {', enterPipStart));
  assert.equal(
    (enterPip.match(/NotePictureInPictureRequest\(contents\);/g) ?? []).length,
    3,
    "desktop enterPip must record all 3 explicit PiP dispatch branches",
  );

  const linuxMedia = cppFunction(
    read("engine/linux/src/ardia/linux/ac_linux_page_media.cc"),
    "LinuxPageMedia::RequestPictureInPicture(",
  );
  assert.match(linuxMedia, /NotePictureInPictureRequest\(contents\);[\s\S]*session->EnterPictureInPicture\(\);/);
  assert.match(linuxMedia, /ArdiaLinuxRequestPictureInPicture\(contents, \*player\)\) \{[\s\S]*NotePictureInPictureRequest\(contents\);/);

  const buildGn = read("engine/chromium/src/chrome/browser/ardia/BUILD.gn");
  const winSources = read("engine/windows/accepted-layer-sources.txt").split("\n");
  for (const name of ["ac_auto_pip.cc", "ac_auto_pip.h"]) {
    assert.ok(buildGn.includes(`"${name}"`), `BUILD.gn must list ${name}`);
    assert.ok(winSources.includes(name), `accepted-layer-sources.txt must list ${name}`);
  }
});
