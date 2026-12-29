import assert from "node:assert/strict";
import { test } from "node:test";
import { appHolders } from "../lib/app-holders.mjs";
import { app, production, read, rust } from "../lib/gpui-source.mjs";

const WAITS = /\b(?:sleep(?:_until|_under)?|timer|import_tick|history_worker)\s*\(/;
const STOPS_SOON = {
  "bookmark_engine/off_main.rs waited": [2, "only runs when no thread could start, and tries again after 5 seconds"],
  "control_ops/challenge.rs look_with": [1, "ends at the call's deadline"],
  "control_ops/challenge.rs open": [2, "ends at the call's deadline"],
  "control_ops/devtools_inspect.rs open": [1, "ends at OPEN_TIMEOUT"],
  "hidden_windows/reservation.rs reserve_hidden": [1, "ends at the caller's deadline"],
  "live/session.rs run_on_coordinator": [1, "ends after LOAD_MAX_TRIES"],
};
const unlisted = (found, listed) => found.filter(({ name }) => found.filter((one) => one.name === name).length > (listed[name]?.[0] ?? 0)).map(({ at }) => at);
const outdated = (found, listed) => Object.keys(listed).filter((name) => found.filter((one) => one.name === name).length < listed[name][0]);

test("a task that waits for a timer or a history worker doesn't keep the app alive (#17542)", () => {
  const files = rust(app).map((path) => ({ path, code: production(read(path)) })).filter(({ code }) => WAITS.test(code));
  const found = appHolders(files.map(({ code }) => code)).flatMap((holders, at) => holders.map(({ fn, line, held }) => {
    const { path } = files[at];
    return { name: `${path.slice(app.length + 1)} ${fn}`, at: `${path}:${line} holds ${held.join(", ")}` };
  }));
  assert.deepEqual(unlisted(found, STOPS_SOON), [], "keep a Weak and upgrade it again after the wait: the app may own this task, and then neither ever goes away");
  assert.deepEqual(outdated(found, STOPS_SOON), [], "lower the count, or remove what no longer waits like this");
});

const WAIT = "sleep(WAIT).await;";
const UP = "let Some(app) = weak.upgrade() else { return };";
const task = (body) => `impl AppCoordinator {\n fn go(&self) {\n  let weak = self.weak();\n  self.spawn(async move {\n${body}\n  });\n }\n}`;
const method = (head, body, owner = "AppCoordinator") => `impl ${owner} {\n ${head} {\n${body}\n }\n}`;
const around = (body) => method("fn go(&self, weak: Weak<Self>)", `if let Some(app) = weak.upgrade() {\n${body}\n}`);

const HELD = [
  task(`${UP}\n${WAIT}`),
  task(`while let Some(app) = weak.upgrade() {\napp.look();\n${WAIT}\n}`),
  method("fn go(self: &Arc<Self>)", `let app = Arc::clone(self);\nself.spawn(async move { loop { app.look(); ${WAIT} } });`),
  method("fn go(self: &Arc<Self>)", `let app = self.clone();\nself.spawn(async move { ${WAIT} app.look(); });`),
  method("async fn follow(self: &Arc<Self>)", `loop { ${WAIT} }`),
  method("async fn go(&self, ready: impl Fn() -> bool)", `loop { ${WAIT} }`),
  method("async fn apply(&self, app: &AppCoordinator)", "history_worker(app, move || prepare()).await;", "Load"),
  task(`let app = weak.upgrade().unwrap();\n${WAIT}`),
  task(`let app = weak.upgrade().unwrap().clone();\n${WAIT}`),
  task(`let app = weak.upgrade()?;\n${WAIT}`),
  task(`let app = match weak.upgrade() { Some(app) => app, None => return };\n${WAIT}`),
  task(`let app = match weak.upgrade() { Some(app) => { app } None => return };\n${WAIT}`),
  task(`let app = match weak.upgrade() { Some(app) if app.state() == READY => { app } _ => return };\n${WAIT}`),
  task(`let app = if let Some(app) = weak.upgrade() { app } else { return };\n${WAIT}`),
  task(`let app = weak.upgrade().filter(|app| app.ready());\n${WAIT}`),
  task(`let (Some(engine), Some(app)) = (engine(), weak.upgrade()) else { return };\n${WAIT}`),
  task(`${UP}\nlet other = app.clone();\ndrop(app);\n${WAIT}`),
  task(`${UP}\nlet other = app;\n${WAIT}`),
  task(`${UP}\nlet _ = app;\n${WAIT}`),
  task(`${UP}\nlet app = app.weak();\n${WAIT}`),
  task(`${UP}\nif ready { drop(app); }\n${WAIT}`),
  task(`match weak.upgrade().unwrap().kind() { Kind::Tab => { ${WAIT} } _ => {} }`),
  task(`${UP}\nlet timer = sleep(WAIT);\nselect(reply, timer).await;`),
  task(`${UP}\nselect(reply, Box::pin(timer(left))).await;`),
  task(`${UP}\nlet work = Work { app };\n${WAIT}`),
  around(`self.spawn(async move { ${WAIT} app.look(); });`),
  around(`let app = app;\nself.spawn(async move { ${WAIT} app.look(); });`),
  around(`let _ = app;\nself.spawn(async move { ${WAIT} app.look(); });`),
  around(`let other = app.clone();\nself.spawn(async move { ${WAIT} other.look(); });`),
  around(`let other = Arc::clone(&app);\nlet third = other.clone();\nself.spawn(async move { ${WAIT} third.look(); });`),
  around(`self.spawn(async move { let app = { prepare(); app }; ${WAIT} app.look(); });`),
  around(`self.spawn(async move { if let Some(app) = other.upgrade() { app.look(); } ${WAIT} app.look(); });`),
  around(`self.spawn(async move { let card = Card { app }; ${WAIT} card.show(); });`),
  method("async fn go(_: &AppCoordinator)", WAIT, "Load"),
  task(`${UP}\nspawn(async { ${WAIT} app.look(); });`),
  task(`${UP}\nlet app = app.weak();\nasync move { ${WAIT} app.upgrade(); }.await;`),
  task(`${UP}\nlet later = async move { ${WAIT} };\nlater.await;\napp.look();`),
  task(`${UP}\nlet later = async move { ${WAIT} };\nif ready { later.await; }\napp.look();`),
  task(`${UP}\nlet later = async move { ${WAIT} };\nif ready { drop(app); later.await; return; }\nlater.await;\napp.look();`),
  task(`${UP}\nlet later = async move { ${WAIT} };\nif ready { let later = other(); later.await; }\nlater.await;`),
  task(`let app = async move { weak.upgrade() }.await;\n${WAIT}`),
  task(`${UP}\nlet app = async move { if ready { return app; } app }.await;\n${WAIT}`),
  task(`${UP}\nmatch app { ref seen => seen.look() }\n${WAIT}`),
  task(`${UP}\nconsume(app, sleep(WAIT).await);`),
  task(`consume((weak.upgrade(), sleep(WAIT).await));`),
  task(`${UP}\nconsume([app, sleep(WAIT).await]);`),
  task(`${UP}\nlet card = Card { app, seen: sleep(WAIT).await };`),
  task(`${UP}\nlet given = Some(app).or(sleep(WAIT).await);`),
  task(`let mut app = None;\nloop { ${WAIT} app = weak.upgrade(); continue; }`),
  task(`let mut app = None;\n'tabs: loop { ${WAIT} for tab in tabs { app = weak.upgrade(); continue 'tabs; } app = None; }`),
  task(`let (count, app) = (0, weak.upgrade().unwrap());\n${WAIT}`),
  task(`${UP}\nlet kept = None.unwrap_or_else(move || app);\n${WAIT}`),
  task(`let later = async { async { ${WAIT} } }.await;\n${UP}\nlater.await;\napp.look();`),
  task(`${UP}\nlet finish = move || drop(app);\n${WAIT}\nfinish();`),
  task(`${UP}\nlet finish = move |_: ()| drop(app);\nfinish(sleep(WAIT).await);`),
  task(`${UP}\nlet back = move || app;\nlet app = back();\nlet other = app.clone();\ndrop(app);\n${WAIT}`),
  task(`${UP}\nlet kept = (move || app)();\n${WAIT}`),
  task(`let app = *Box::new(weak.upgrade().unwrap());\n${WAIT}`),
  task(`${UP}\nSome(app).map_or(sleep(WAIT).await, |app| drop(app));`),
  task(`${UP}\nmatch Some(app) { _ => sleep(WAIT).await }`),
  ...["(app, 1).0", "[app][0]", "Work { app: app }.app", "Some(app).into_iter().next()", "Some(app).unwrap_or_default()", "Some(app).map(Box::new)", "Some(app).map(wrap)", "vec![app]"].map((passed) => task(`${UP}\nlet app = ${passed};\n${WAIT}`)),
  task(`let kept = (move || weak.upgrade())();\n${WAIT}`),
  task(`let kept = vec![weak.upgrade()];\n${WAIT}`),
  task(`${UP}\nlet show = move || app.look();\nshow();\n${WAIT}\nshow();`),
  task(`${UP}\nlet back = move || app;\nlet app = back();\n${WAIT}`),
  task(`${UP}\nlet kept = Some(1).map(|_| app);\n${WAIT}`),
  task(`weak.upgrade().map(|app| async move { ${WAIT} app.look(); }).unwrap().await;`),
  task(`${UP}\nif ready && { drop(app); true } { return; }\n${WAIT}`),
  task(`${UP}\nif ready && { drop(app); true } { look(); } else { ${WAIT} }`),
  task(`${UP}\nif ready || { drop(app); true } { ${WAIT} }`),
  task(`${UP}\nif !(ready && { drop(app); true }) { ${WAIT} }`),
  task(`${UP}\nif let Some(tab) = tab && { drop(app); true } { return; }\n${WAIT}`),
  task(`${UP}\nlet ref seen = app;\n${WAIT}`),
  task(`${UP}\nfor one in [app] { ${WAIT} one.look(); }`),
  task(`${UP}\nfor tab in tabs { ${WAIT} }`),
  task(`${UP}\nlet mut later = Box::pin(async move { ${WAIT} app.look(); });\nlater.as_mut().await;`),
  task(`${UP}\nlet mut kept = Vec::new();\nkept.push(app);\n${WAIT}`),
  task(`${UP}\nlet names = tabs.map(|tab| { if tab.closed { return None; } Some(tab) });\n${WAIT}`),
  task(`${UP}\n'scope: { if ready { break 'scope; } look(); }\n${WAIT}`),
  task(`let app = 'found: { if ready { break 'found weak.upgrade(); } None };\n${WAIT}`),
  task(`let app = loop { if let Some(app) = weak.upgrade() { break app; } };\n${WAIT}`),
  task(`${UP}\nlet later = async { ${WAIT} app.look(); };\nlater.await;`),
  task(`let mut app = None;\nloop {\n${WAIT}\napp = weak.upgrade();\n}`),
];
const LET_GO = [
  task(`while let Some(app) = weak.upgrade() {\ndrop(app);\n${WAIT}\n}`),
  task(`if let Some(app) = weak.upgrade() { app.look(); }\n${WAIT}`),
  task(`${WAIT}\n${UP}\napp.look();`),
  task(`loop {\n${WAIT}\n${UP}\napp.look();\n}`),
  method("async fn apply(&self, app: &Weak<AppCoordinator>)", "history_worker(app, move || prepare()).await;", "Load"),
  method("fn go(&self)", `let search = self.clone();\nspawn(async move { ${WAIT} search.look(); });`, "Search"),
  task(`let ready = match weak.upgrade() { Some(app) => { app.ready() } None => return };\n${WAIT}`),
  task(`let ready = weak.upgrade().map(|app| app.ready());\n${WAIT}`),
  task(`let ready = weak.upgrade().filter(|app| app.ready()).is_some();\n${WAIT}`),
  task(`let app = weak.upgrade().unwrap().weak();\n${WAIT}`),
  task(`if weak.upgrade().is_none() { return; }\n${WAIT}`),
  task(`match weak.upgrade() { Some(app) => app.look(), None => { ${WAIT} } }`),
  task(`let Some(app) = weak.upgrade() else { ${WAIT} return };\napp.look();`),
  task(`${UP}\nlet app = drop(app);\n${WAIT}`),
  task(`${UP}\nlet other = app;\ndrop(other);\n${WAIT}`),
  task(`${UP}\nif ready { drop(app); ${WAIT} return; }\napp.look();`),
  task(`${UP}\nspawn(async move { ${WAIT} });`),
  task(`${UP}\nspawn(async { let app = 1; ${WAIT} look(app); });`),
  task(`${UP}\nspawn(async move { let app = 1; ${WAIT} look(app); });`),
  around(`self.spawn(async move { ${WAIT} view.app.look(); show(Card { app: 1 }); });`),
  around(`let other = app.clone();\nlet other = other.weak();\nself.spawn(async move { ${WAIT} other.upgrade(); });`),
  task(`${UP}\nlet later = async move { drop(app); ${WAIT} };\nlater.await;`),
  task(`${UP}\nlet later = async { drop(app); ${WAIT} };\nlater.await;`),
  task(`${UP}\nasync { drop(app); }.await;\n${WAIT}`),
  task(`${UP}\nlet mut later = Box::pin(async move { drop(app); ${WAIT} });\nlater.as_mut().await;`),
  task(`${UP}\nlet mut later = Box::pin(async move { drop(app); ${WAIT} });\n(&mut later).await;`),
  task(`${UP}\nfor one in [app] { one.look(); }\n${WAIT}`),
  task(`let (app, count) = (weak.upgrade().unwrap(), 0);\ndrop(app);\n${WAIT}`),
  task(`let (app, _) = (weak.upgrade().unwrap(), "a, b");\ndrop(app);\n${WAIT}`),
  task(`let (_, count) = (weak.upgrade(), 0);\n${WAIT}`),
  task(`${UP}\nlet finish = move || drop(app);\nfinish();\n${WAIT}`),
  task(`${UP}\nlet boxed = Box::new(app);\nlet app = *boxed;\ndrop(app);\n${WAIT}`),
  task(`let name = weak.upgrade().unwrap().name;\n${WAIT}`),
  task(`let name = weak.upgrade().as_ref().map(|app| app.name());\n${WAIT}`),
  task(`let count = weak.upgrade().map(count_of);\n${WAIT}`),
  task(`match weak.upgrade() { Some(app) => app.look(), _ => { ${WAIT} } }`),
  task(`${UP}\nlet count = count_of(&app);\nlet other = count.clone();\ndrop(app);\n${WAIT}`),
  task(`${UP}\nlet later = async { async { ${WAIT} } }.await;\ndrop(app);\nlater.await;`),
  task(`loop { ${WAIT} ${UP} if app.ready() { continue; } app.look(); }`),
  task(`${UP}\nlet count = None.unwrap_or_else(|| app.count());\ndrop(app);\n${WAIT}`),
  task(`${UP}\nif ready && { drop(app); true } { ${WAIT} }`),
  task(`${UP}\nif ready || { drop(app); true } { return; }\n${WAIT}`),
  task(`${UP}\nif !(ready || { drop(app); true }) { ${WAIT} }`),
  task(`${UP}\nif ready || { app.look(); true } { drop(app); ${WAIT} return; }`),
  task(`${UP}\n'scope: { drop(app); if ready { break 'scope; } look(); }\n${WAIT}`),
  task(`${UP}\nconsume(app, ready);\n${WAIT}`),
  task(`${UP}\nlet names = tabs.map(|tab| { drop(tab); 1 });\ndrop(app);\n${WAIT}`),
  task(`loop {\nlet Some(app) = weak.upgrade() else { return };\napp.look();\ndrop(app);\nselect(moved, timer(left)).await;\n}`),
  task(`let Some(mut app) = weak.upgrade() else { return };\nloop {\napp.look();\ndrop(app);\n${WAIT}\nlet Some(again) = weak.upgrade() else { return };\napp = again;\n}`),
  task(`${UP}\nlet weak = app.weak();\nlet later = async move { ${WAIT} weak.upgrade(); };\ndrop(app);\nlater.await;`),
  task(`${UP}\nlet later = async move { ${WAIT} };\nif ready { let later = other(); later.await; }`),
  task(`${UP}\nlet later = async move { ${WAIT} };\nspawn(later);`),
];

test("the rule finds each way a waiting task holds the app", () => {
  const found = appHolders([...HELD, ...LET_GO]).map((holders) => holders.length);
  assert.deepEqual(HELD.filter((_, at) => found[at] !== 1), [], "these hold the app across one wait");
  assert.deepEqual(LET_GO.filter((_, at) => found[HELD.length + at] !== 0), [], "these let go of the app in time");
});

function generated(count) {
  let seed = 7;
  const roll = (sides) => {
    seed = (seed + 0x6d2b79f5) | 0;
    let mixed = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) % sides;
  };
  const NAMES = ["a", "b", "c"];
  const anyName = () => NAMES[roll(NAMES.length)];
  const copy = ({ named, all }) => {
    const kept = all.map((one) => ({ ...one }));
    return { all: kept, named: Object.fromEntries(Object.entries(named).map(([name, one]) => [name, kept[all.indexOf(one)]])) };
  };
  const holds = ({ all }) => all.some((one) => one.live && one.strong);
  const steps = (scope, most) => Array.from({ length: roll(most) }, () => {
    const [to, from, kind] = [anyName(), anyName(), roll(13)];
    const source = scope.named[from]?.live ? scope.named[from] : null;
    const bind = (strong, value) => {
      scope.all.push((scope.named[to] = { strong, live: true }));
      return `let ${to} = ${value};`;
    };
    if (kind === 0) return bind(true, "weak.upgrade().unwrap()");
    if (kind === 1) return bind(false, "weak.upgrade().map(|app| app.ready())");
    if (kind === 2) return bind(true, "match weak.upgrade() { Some(app) => { app } None => return }");
    if (kind === 8) return "let count = tabs.map(|tab| { if tab.closed { return 1; } 2 });";
    if (!source) return "look();";
    if (kind === 3) return bind(source.strong, `${from}.clone()`);
    if (kind === 4) return source.strong ? bind(false, `${from}.weak()`) : "look();";
    if (kind === 5) return `let _ = ${from};`;
    if (kind === 9) return `match ${from} { ref seen => seen.look() }`;
    if (kind === 12) {
      delete scope.named[from];
      return `if ready && { drop(${from}); false } { return; }`;
    }
    source.live = false;
    if (kind === 10) return bind(source.strong, `async move { ${from} }.await`);
    if (kind === 11) {
      const made = bind(source.strong, "Vec::new()");
      return to === from ? made.replace("Vec::new()", from) : `${made} ${to}.push(${from});`;
    }
    return kind === 6 ? bind(source.strong, from) : `drop(${from});`;
  });
  return Array.from({ length: count }, () => {
    const scope = { named: {}, all: [] };
    const lines = steps(scope, 7);
    const used = NAMES.filter((name) => scope.named[name]?.live && roll(2));
    const dropped = used.filter(() => roll(4) === 0);
    const own = roll(3) ? null : NAMES[roll(3)];
    const mine = used.filter((name) => name !== own || dropped.includes(name));
    const inside = mine.some((name) => scope.named[name].strong && !dropped.includes(name));
    const body = [...dropped.map((name) => `drop(${name});`), own ? `let ${own} = 1;` : "", WAIT, ...used.filter((name) => !dropped.includes(name)).map((name) => `${name}.look();`)].join(" ");
    const shape = roll(6);
    if (shape === 5) {
      const given = NAMES.filter((name) => scope.named[name]?.live && roll(2));
      return { code: task([...lines, `consume(${[...given, "sleep(WAIT).await"].join(", ")});`].join("\n")), want: holds(scope) };
    }
    if (shape === 0) return { code: task([...lines, WAIT].join("\n")), want: holds(scope) };
    if (shape === 1) return { code: task([...lines, `spawn(async move { ${body} });`].join("\n")), want: inside };
    for (const name of mine) scope.named[name].live = false;
    if (shape === 2) return { code: task([...lines, `${roll(2) ? "async move" : "async"} { ${body} }.await;`].join("\n")), want: inside || holds(scope) };
    lines.push(`let later = async move { ${body} };`);
    if (shape === 3) return { code: task([...lines, ...steps(scope, 4), "spawn(later);"].join("\n")), want: inside };
    const early = copy(scope);
    const branch = steps(early, 3);
    lines.push(`if ready {\n${[...branch, "later.await;", "return;"].join("\n")}\n}`, ...steps(scope, 3), "later.await;");
    return { code: task(lines.join("\n")), want: inside || holds(early) || holds(scope) };
  });
}

test("the rule agrees with 400 generated tasks whose answer is worked out on its own", () => {
  const tasks = generated(400);
  const found = appHolders(tasks.map(({ code }) => code));
  assert.ok(tasks.some(({ want }) => want) && tasks.some(({ want }) => !want));
  assert.deepEqual(tasks.filter(({ want }, at) => (found[at].length > 0) !== want).slice(0, 3), []);
});

test("a listed place can't gain another wait, and the list only shrinks", () => {
  const found = [{ name: "a.rs one", at: "a.rs:1" }, { name: "a.rs one", at: "a.rs:2" }];
  assert.deepEqual(unlisted(found, { "a.rs one": [2] }), []);
  assert.deepEqual(unlisted(found, { "a.rs one": [1] }), ["a.rs:1", "a.rs:2"]);
  assert.deepEqual(unlisted(found, {}), ["a.rs:1", "a.rs:2"]);
  assert.deepEqual(outdated(found, { "a.rs one": [3], "b.rs two": [1] }), ["a.rs one", "b.rs two"]);
});
