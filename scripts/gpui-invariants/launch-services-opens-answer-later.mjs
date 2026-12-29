import assert from "node:assert/strict";
import { test } from "node:test";
import { app, files, production, read, withoutComments } from "../lib/gpui-source.mjs";

const synchronousOpens = (text) => {
  const code = withoutComments(text).replace(/\b[bc]?r(#*)"[\s\S]*?"\1|(?:\b[bc])?"(?:[^"\\\n]|\\[\s\S])*"|'(?:[^'\\\n]|\\.)'/g, (literal) => {
    const selector = literal.match(/^[bcr]*#*"(openURL:[\w:]*)(?:\\0)?"#*$/)?.[1];
    return selector ? `${selector};` : '""';
  });
  const answersLater = (from) => {
    let depth = 0;
    for (const [token] of code.slice(from).matchAll(/[[({\])};]|\bconfiguration\s*:/g)) {
      if (depth === 0 && token.startsWith("configuration")) return true;
      if ("[({".includes(token)) depth += 1;
      else if ("])}".includes(token)) depth -= 1;
      if (depth < 0 || (depth === 0 && token === ";")) return false;
    }
    return false;
  };
  const bare = [...code.matchAll(/\bopenURL\s*:/g)].filter((found) => !answersLater(found.index + found[0].length));
  return bare.length + (code.match(/(?:\.|::)\s*openURL\s*\(/g)?.length ?? 0);
};

test("a link or file reaches Launch Services only through an open that answers later, never a bare openURL: on the GPUI thread (#8850)", () => {
  assert.equal(synchronousOpens("let _: bool = msg_send![workspace, openURL: &*target];"), 1);
  assert.equal(synchronousOpens("NSWorkspace::sharedWorkspace().openURL(&url);"), 1);
  assert.equal(synchronousOpens("NSWorkspace::openURL(&NSWorkspace::sharedWorkspace(), &url);"), 1);
  assert.equal(synchronousOpens('let example = r#"first " NSWorkspace::openURL(&workspace, &url) " last"#;'), 0);
  for (const selector of ['"openURL:"', '@"openURL:"', 'r"openURL:"', 'r#"openURL:"#', 'c"openURL:"', 'cr#"openURL:"#', 'b"openURL:\\0"', 'br"openURL:"']) {
    assert.equal(synchronousOpens(`let selector = ${selector};`), 1, selector);
  }
  assert.equal(synchronousOpens('inst!(a, c"NSWorkspace", "openURL:", (Object) -> Bool);'), 1);
  assert.equal(synchronousOpens("msg_send![workspace, openURL: &*target, configuration: &*config, completionHandler: &*done]"), 0);
  assert.equal(synchronousOpens("[NSWorkspace.sharedWorkspace openURL:url\n  configuration:[NSWorkspaceOpenConfiguration configuration]\n  completionHandler:^{}];"), 0);
  assert.equal(synchronousOpens("sel!(openURL:configuration:completionHandler:)"), 0);
  assert.equal(synchronousOpens("[workspace openURL:[NSURL URLWithString:url] configuration:config completionHandler:done];"), 0);
  assert.equal(synchronousOpens("[workspace openURL:[NSURL URLWithString:url configuration:config]];"), 1);
  assert.equal(synchronousOpens('Sel::register(c"openURL:configuration:completionHandler:");'), 0);
  assert.equal(synchronousOpens('[workspace openURL:[NSURL URLWithString:@"myapp:configuration:value"]];'), 1);
  assert.equal(synchronousOpens("[workspace openURL\n:url]; NSWorkspace::sharedWorkspace().openURL (&url);"), 2);
  assert.equal(synchronousOpens("[workspace openURL : url configuration : config completionHandler : done];"), 0);
  const scanned = [...files("crates", (path) => /\.(?:rs|mm?|h)$/.test(path)), ...files("third_party/gpui", (path) => /\.(?:rs|mm?|h)$/.test(path))];
  assert.ok(scanned.length > 1000);
  assert.deepEqual(
    scanned.filter((path) => synchronousOpens(read(path)) > 0),
    ["crates/ardia-app/src/sync_engine/actions/macos.rs"],
    "only the sync worker thread may wait on Launch Services; everything else uses open_external_url, open_path or openURL:configuration:completionHandler: off the main thread",
  );
  assert.match(read("crates/ardia-app/src/sync_engine/ui_bridge.rs"), /std::thread::Builder::new\(\)\s*\.name\("ardia-sync-action"\.into\(\)\)/, "the exempt open runs on its own thread");

  const external = production(read("crates/ardia-webkit/src/page_safety.rs")).split("\nfn open_external(")[1]?.split("\n}\n")[0] ?? "";
  assert.match(external, /ardia_engine::macos::platform::open_external_url\(url\)[\s\S]*host\.external_opening\(url, from, opening\)/, "WebKit external links are opened off the main thread and handed to the host with their reply");
  const adapter = production(read(`${app}/webkit/host/macos.rs`)).split("fn external_opening(")[1]?.split("\n    }\n")[0] ?? "";
  assert.match(adapter, /\.window_id\.clone\(\)[\s\S]*coordinator\.spawn\(async move \{[\s\S]*window_after_app_link_opened\(&url, window, opening\)/, "the window an app link started in is read before the open, so Move Tab to Window can't retarget Little Ardia's close");
  const email = production(read(`${app}/app_commands/macos.rs`)).split("pub(crate) fn open_external(")[1]?.split("\n}\n")[0] ?? "";
  assert.match(email, /open_external_url\(url\)[\s\S]*coordinator\.spawn\(/, "Email Page Link waits for its answer on the executor");
  const gpui = withoutComments(read("third_party/gpui/gpui_macos/src/platform.rs")).split("fn open_url(&self")[1]?.split("\n    }\n")[0] ?? "";
  assert.match(gpui, /background_executor[\s\S]*openURL: &\*target,\s*configuration: &\*configuration,\s*completionHandler: &\*done/, "cx.open_url asks Launch Services from the background executor");
});
