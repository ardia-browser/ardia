import assert from "node:assert/strict";
import { test } from "node:test";
import { app, functionBody, production, read } from "../../../scripts/lib/gpui-source.mjs";

const launchOpenPath = `${app}/launch_open.rs`;
const handoffPath = `${app}/launch_open/handoff.rs`;
const forwardPath = `${app}/instance/unix/forward.rs`;

function checkLaunchHandoffProfilePinned(source) {
  const launchOpen = production(source(launchOpenPath));
  assert.match(launchOpen, /\bstruct LaunchProgress \{[\s\S]*?\bprofile: Option<ProfileId>,/);

  const handoff = production(source(handoffPath));
  const checkDest = functionBody(handoff, "check_destination") ?? "";
  assert.match(checkDest, /\bdestination_stop\(private, self\.profile\.as_ref\(\),/);
  assert.match(checkDest, /\bPROFILE_CHANGED\b/);
  assert.match(checkDest, /"no_window"/);

  const openDecided = functionBody(launchOpen, "open_decided") ?? "";
  const checkAt = openDecided.indexOf("self.check_destination(app, private)?;");
  const settingsAt = openDecided.indexOf("opened_as_settings(");
  assert.ok(checkAt >= 0 && settingsAt > checkAt, "open_decided checks destination before opening settings");
  assert.match(openDecided, /if !private \{\s*self\.profile = Some\(/);
  assert.match(openDecided, /ActionError::Invalid\(NewTab::PROFILE_MOVED\) => \{\s*ControlError::new\(PROFILE_CHANGED, NewTab::PROFILE_MOVED\)/);

  const decideLink = functionBody(launchOpen, "decide_link") ?? "";
  assert.match(decideLink, /profile:\s*self\.profile\.clone\(\)/);
  assert.doesNotMatch(decideLink, /\.window\(id\.as_str\(\)\)\s*\.map\(\|w\| w\.profile_id\.clone\(\)\)/);
  const outsideAt = decideLink.indexOf("decide_outside_opening_then(");
  const receiveAwaitAt = decideLink.indexOf(".await");
  const admittedAt = decideLink.indexOf("admitted_link(");
  const allowsAt = decideLink.indexOf("handoff::allows_link(");
  const openDecidedAt = allowsAt >= 0 ? decideLink.indexOf("self.open_decided(", allowsAt) : -1;
  const firstCheck = decideLink.indexOf("self.check_destination(");
  const secondCheck = receiveAwaitAt >= 0 ? decideLink.indexOf("self.check_destination(", receiveAwaitAt) : -1;
  const thirdCheck = allowsAt >= 0 ? decideLink.indexOf("self.check_destination(", allowsAt) : -1;
  assert.ok(firstCheck >= 0 && firstCheck < outsideAt, "decide_link checks destination before tab.opening");
  assert.ok(secondCheck > receiveAwaitAt && secondCheck < admittedAt, "decide_link checks destination after tab.opening");
  assert.ok(thirdCheck > allowsAt && thirdCheck < openDecidedAt, "decide_link checks destination after link.opening");

  const deliver = functionBody(handoff, "deliver") ?? "";
  const entryCheckAt = deliver.indexOf("self.progress.check_destination(app, self.private)");
  const loopAt = deliver.indexOf("urls.into_iter()");
  assert.ok(entryCheckAt >= 0 && loopAt > entryCheckAt, "deliver checks destination before filtering batch urls");
  assert.match(deliver, /return self\.stopped\(error, accepted\);/);

  const stopped = functionBody(handoff, "stopped") ?? "";
  assert.match(stopped, /\bPROFILE_CHANGED => PROFILE_CHANGED,/);
  assert.match(stopped, /"no_window" if self\.progress\.window\.is_some\(\) => WINDOW_CLOSED,/);
  assert.match(stopped, /json!\(\{"accepted": accepted, "stopped": reason\}\)/);
  assert.doesNotMatch(stopped, /"continuation"/);

  const forward = production(source(forwardPath));
  const send = functionBody(forward, "send") ?? "";
  assert.match(send, /reply\.get\("stopped"\)/);
  assert.match(send, /match \(reason\.as_str\(\), reply\.get\("continuation"\)\)/);
  assert.match(send, /\(Some\(crate::launch_open::PROFILE_CHANGED\), None\)/);
  assert.match(send, /\(Some\(crate::launch_open::WINDOW_CLOSED\), None\)/);
  assert.match(send, /skipped\.extend\(offset \+ 1\.\.=urls\.len\(\)\);/);
}

const changed = (target, from, to) => {
  const original = read(target);
  assert.ok(original.includes(from), `${target} still contains expected snippet`);
  const mutated = original.replace(from, to);
  return (path) => (path === target ? mutated : read(path));
};

test("launch handoffs pin the window profile and stop without continuation on profile change or close", () => {
  checkLaunchHandoffProfilePinned(read);
  for (const source of [
    changed(
      launchOpenPath,
      "profile: self.profile.clone(),",
      "profile: self.window.as_ref().and_then(|id| app.store().snapshot().window(id.as_str()).map(|w| w.profile_id.clone())),",
    ),
    changed(launchOpenPath, "self.check_destination(&app, false)?;\n            let ask =", "let ask ="),
    changed(launchOpenPath, "self.check_destination(app()?.as_ref(), false)?;\n        if let Some(url)", "if let Some(url)"),
    changed(launchOpenPath, "self.check_destination(&app, false)?;\n            if allowed", "if allowed"),
    changed(
      launchOpenPath,
      "self.check_destination(app, private)?;\n        if url.as_deref().is_some_and(",
      "if url.as_deref().is_some_and(",
    ),
    changed(
      handoffPath,
      "if let Err(error) = self.progress.check_destination(app, self.private) {\n            return self.stopped(error, accepted);\n        }",
      "",
    ),
    changed(
      handoffPath,
      'Ok(json!({"accepted": accepted, "stopped": reason}))',
      'Ok(json!({"accepted": accepted, "stopped": reason, "continuation": "next"}))',
    ),
    changed(
      forwardPath,
      'if let Some(reason) = reply.get("stopped") {',
      'if let Some(reason) = Option::<&Value>::None {',
    ),
  ]) assert.throws(() => checkLaunchHandoffProfilePinned(source), assert.AssertionError);
});
