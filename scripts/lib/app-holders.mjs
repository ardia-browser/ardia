import { rustTrees } from "./rust-tree.mjs";

const WAIT = /^(?:sleep(?:_until|_under)?|timer|import_tick|history_worker)$/;
const SAME_VALUE = /^(?:unwrap|expect|filter|ok_or|ok_or_else|unwrap_or|unwrap_or_default|unwrap_or_else|or|or_else|into|try_into|into_iter|into_inner|collect|ok|inspect|take|fuse|boxed|boxed_local)$/;
const GIVES_CLOSURE_RESULT = /^(?:map|and_then|map_or|map_or_else|is_some_and|is_none_or)$/;
const BORROWS = /^(?:as_ref|as_mut|as_deref|borrow|deref|iter|next)$/;
const WRAPS = /(?:^|::)(?:[A-Z]\w*|new|from|identity)$/;
const HOLDING = { app: true, holds: true, futures: [] };
const NEVER_RETURNS = /^(?:panic|unreachable|todo|unimplemented)$/;
const NOTHING = { app: false, holds: false, futures: [] };
const flat = (node) => [node, ...node.children.flatMap(flat)];
const futureHolds = (value) => value.futures.some((future) => future.holds);
const together = (values) => ({ app: values.some((value) => value.app), holds: values.some((value) => value.holds), futures: [...new Set(values.flatMap((value) => value.futures))] });
const places = (tuple) => {
  let place = 0;
  return tuple.children.map((child) => (place += child.before.split(",").length - 1));
};
const lastName = (text) => /(\w+)\s*$/.exec(text)?.[1] ?? "";

class State {
  constructor(vars = new Map(), temporaries = 0) {
    Object.assign(this, { vars, temporaries, kept: 0, dead: false });
  }
  copy() {
    const next = new State(new Map([...this.vars].map(([id, one]) => [id, { ...one }])), this.temporaries);
    Object.assign(next, { kept: this.kept, dead: this.dead });
    return next;
  }
  become(states) {
    const alive = states.filter((state) => !state.dead);
    this.dead = alive.length === 0;
    if (this.dead) return;
    const vars = new Map();
    for (const [id, one] of alive[0].vars) {
      const all = alive.map((state) => state.vars.get(id)).filter(Boolean);
      if (all.length === alive.length) vars.set(id, { ...one, ...together(all) });
    }
    this.vars = vars;
    this.temporaries = Math.max(...alive.map((state) => state.temporaries));
  }
  leave(depth) {
    for (const [id, one] of this.vars) if (one.depth > depth) this.vars.delete(id);
  }
  find(name) {
    return [...this.vars].filter(([, one]) => one.name === name).at(-1);
  }
}

class Body {
  constructor(report, inApp) {
    Object.assign(this, { report, inApp, depth: 0, waited: new Set(), used: new Set(), taken: new Set(), returned: [], loops: [] });
  }

  bind(state, name, value, owned = true) {
    state.vars.set(Symbol(name), { app: value.app, holds: value.holds, futures: value.futures, once: value.once, gives: value.gives, name, owned, depth: this.depth });
  }

  scoped(state, work) {
    this.depth += 1;
    const value = work();
    this.depth -= 1;
    state.leave(this.depth);
    return value;
  }

  take(state, value) {
    const one = value.place && state.vars.get(value.place);
    if (!one) return value;
    const { app, holds, futures, once, gives } = one;
    if (!one.owned) return { app, holds: false, futures };
    this.taken.add(value.place);
    Object.assign(one, { holds: false, futures: [] });
    return { app, holds, futures, once, gives };
  }

  moved(state, node) {
    return node ? this.take(state, this.value(state, node)) : NOTHING;
  }

  each(state, nodes, live = []) {
    const before = state.temporaries;
    const count = (value) => {
      if (value.holds || futureHolds(value)) state.temporaries += 1;
      return value;
    };
    live.forEach(count);
    const values = nodes.map((node) => count(this.moved(state, node)));
    state.temporaries = before;
    return values;
  }

  wait(state, value) {
    const waits = new Set(value.futures.flatMap((future) => [...future.waits]));
    const holders = [...state.vars.values()].filter((one) => one.holds || one.futures.some((future) => future.holds && !value.futures.includes(future))).map((one) => one.owned ? one.name : `its caller's ${one.name}`);
    if (state.temporaries) holders.push("a temporary");
    for (const at of waits) {
      this.waited.add(at);
      const inside = value.holds || value.futures.some((future) => future.holds && !future.waits.has(at));
      if (holders.length || inside) this.report(at, inside ? [...holders, "what it waits for"] : holders);
    }
    return together(value.futures.map((future) => future.gives ?? NOTHING));
  }

  names(pattern) {
    return flat(pattern).filter((node) => {
      if (node.kind === "shorthand_field_identifier") return true;
      if (node.kind !== "identifier" || !/^[a-z_]\w*$/.test(node.text) || node.text === "_") return false;
      return node.parent.kind !== "scoped_identifier" && !(node.parent.kind === "tuple_struct_pattern" && node.parent.children[0] === node);
    }).map((node) => {
      const ref = inside(node, "ref_pattern");
      return { name: node.text, isRef: Boolean(ref && ref.start >= pattern.start) };
    });
  }

  match(state, pattern, value) {
    if (pattern.kind === "tuple_pattern" && value.parts && !pattern.text.includes("..")) {
      const at = places(pattern);
      pattern.children.forEach((child, index) => this.match(state, child, value.parts[at[index]] ?? NOTHING));
      return;
    }
    const names = this.names(pattern);
    const given = names.some(({ isRef }) => !isRef) ? this.take(state, value) : value;
    if (!names.length && value.holds && !value.place && /\b(?:Some|Ok)\s*\(/.test(pattern.text)) state.temporaries += 1;
    for (const { name, isRef } of names) this.bind(state, name, isRef ? { ...given, holds: false } : given, !value.borrowed && !isRef);
    if (names.every(({ isRef }) => isRef) && names.length && value.holds && !value.place) state.temporaries += 1;
  }

  inner(state, node, moves, params, isFuture) {
    const outer = [...state.vars.keys()];
    const run = (vars, report) => {
      const body = new Body(report, this.inApp);
      const inside = new State(vars);
      body.depth = 1;
      if (params) for (const { name } of body.names(params)) body.bind(inside, name, NOTHING);
      const value = body.moved(inside, node);
      body.result = together([value, ...body.returned]);
      return body;
    };
    const copies = (keeps) => new Map([...state.vars].map(([id, one]) => [id, { ...one, depth: 0, ...(keeps(id) ? {} : { holds: false, futures: [] }) }]));
    const { used, taken } = run(copies(() => true), () => {});
    const captured = outer.filter((id) => used.has(id));
    captured.forEach((id) => this.used.add(id));
    const { waited, result } = run(copies((id) => used.has(id)), this.report);
    const holds = captured.some((id) => state.vars.get(id).holds || futureHolds(state.vars.get(id)));
    const given = captured.filter((id) => moves || taken.has(id));
    const carries = given.some((id) => state.vars.get(id).holds || futureHolds(state.vars.get(id)));
    given.forEach((id) => this.take(state, { place: id }));
    return isFuture ? { ...NOTHING, futures: [{ holds, waits: waited, gives: result }] } : { ...NOTHING, holds: carries, futures: result.futures, gives: result, once: captured.some((id) => taken.has(id)) };
  }

  call(state, node) {
    const [callee, list] = [node.children[0], node.children.find((child) => child.kind === "arguments")];
    const target = callee.kind === "generic_function" ? callee.children[0] : callee;
    const method = target.kind === "field_expression" ? target.children.at(-1).text : null;
    const name = method ?? lastName(target.text);
    const args = list?.children ?? [];
    const receiver = method && this.value(state, target.children[0]);
    const called = !method && target.kind !== "scoped_identifier" ? this.value(state, target) : NOTHING;
    const { once, gives } = called.place ? state.vars.get(called.place) ?? {} : called;
    if (WAIT.test(name)) {
      const given = together(this.each(state, args));
      return { ...given, futures: [...given.futures, { holds: false, waits: new Set([node.start]) }] };
    }
    if (method === "upgrade") return HOLDING;
    if (method === "clone" || method === "cloned") return { app: receiver.app, holds: receiver.app, futures: [] };
    if (method && BORROWS.test(method)) return receiver.place || receiver.borrowed ? { app: receiver.app, holds: false, futures: receiver.futures, borrowed: true } : receiver;
    if (!method && name === "clone") {
      const { app } = args.length ? this.value(state, args[0]) : NOTHING;
      return { app, holds: app, futures: [] };
    }
    if (!method && name === "drop") {
      args.forEach((arg) => this.moved(state, arg));
      return NOTHING;
    }
    if (method && SAME_VALUE.test(method)) {
      const kept = this.take(state, receiver);
      return together([kept, ...this.each(state, args, [kept]).map((arg) => arg.closure ? arg.gives : arg)]);
    }
    if (method && GIVES_CLOSURE_RESULT.test(method)) {
      const given = this.take(state, receiver);
      const isUnknown = !/\.upgrade\(\)\s*$/.test(target.children[0].text);
      const passes = (arg) => WRAPS.test(arg.text) || (isUnknown && /identifier$/.test(arg.kind));
      return together([...this.each(state, args, [given]).map((value) =>
        value.closure ? together([value.gives, this.apply(state, value.closure, given)]) : value), args.some(passes) ? given : NOTHING]);
    }
    if (receiver?.holds && !receiver.place) state.temporaries += 1;
    const values = this.each(state, args, called.place ? [] : [called]);
    if (once) this.take(state, called);
    const given = together([...values, gives ?? NOTHING]);
    const root = method && given.holds && flat(target.children[0]).find((child) => child.kind === "identifier" || child.kind === "self");
    const [, keeper] = (root && state.find(root.text)) || [];
    if (keeper?.owned) Object.assign(keeper, { app: true, holds: true });
    const futures = [...given.futures, ...(receiver?.futures ?? [])];
    return { ...given, app: given.holds, futures: /spawn/.test(name) ? futures.map((future) => ({ ...future, holds: false })) : futures };
  }

  apply(state, closure, given) {
    const own = state.copy();
    const body = new Body(this.report, this.inApp);
    body.depth = this.depth + 1;
    const params = closure.children.find((child) => child.kind === "closure_parameters");
    if (params) body.match(own, params, given);
    const value = body.moved(own, closure.children.findLast((child) => child !== params));
    return together([value, ...body.returned]);
  }

  macro(state, node) {
    const name = lastName(node.text.slice(0, node.text.indexOf("!")));
    if (NEVER_RETURNS.test(name)) state.dead = true;
    const words = flat(node).filter((child) => (child.kind === "identifier" || child.kind === "self") && !/\.\s*$/.test(child.before) && child.parent.kind === "token_tree");
    const waits = words.filter((word) => WAIT.test(word.text)).map((word) => ({ holds: false, waits: new Set([word.start]) }));
    const given = together(words.map((word) => this.value(state, word)));
    const value = { ...NOTHING, futures: [...given.futures, ...waits] };
    if (name === "vec") return together([...words.map((word) => this.moved(state, word)), /\.\s*upgrade\s*\(/.test(node.text) ? HOLDING : NOTHING]);
    if (/^(?:try_)?join$|^select(?:_biased)?$/.test(name)) return this.wait(state, value);
    return name === "pin" ? value : NOTHING;
  }

  block(state, node) {
    return this.scoped(state, () => {
      let value = NOTHING;
      const before = [state.temporaries, state.kept];
      const loop = { label: node.children[0]?.kind === "label" ? /^'(\w+)/.exec(node.text)?.[1] : null, ends: [], values: [], isBlock: true };
      this.loops.push(loop);
      state.kept = state.temporaries;
      for (const child of node.children) {
        if (state.dead) break;
        if (["function_item", "impl_item", "label"].includes(child.kind)) continue;
        const tail = child === node.children.at(-1) && !child.text.endsWith(";") && child.kind !== "let_declaration";
        value = this.value(state, child);
        value = tail ? this.take(state, value) : NOTHING;
        state.temporaries = state.kept;
      }
      this.loops.pop();
      const gives = state.dead ? NOTHING : value;
      if (loop.ends.length) state.become([...loop.ends, state.copy()]);
      [state.temporaries, state.kept] = before;
      return loop.values.length ? together([gives, ...loop.values]) : gives;
    });
  }

  branch(state, runs) {
    const ends = runs.map((run) => {
      const own = state.copy();
      const value = run(own);
      return { own, value };
    });
    state.become(ends.map(({ own }) => own));
    return together(ends.filter(({ own }) => !own.dead).map(({ value }) => value));
  }

  loop(state, node, once) {
    const body = node.children.at(-1);
    const loop = { label: /^'(\w+)/.exec(node.text)?.[1], ends: [], next: [], values: [] };
    this.loops.push(loop);
    const enter = state.copy();
    for (let turn = 0; turn < 2; turn += 1) {
      const own = enter.copy();
      this.scoped(own, () => {
        once(own, loop);
        this.block(own, body);
      });
      for (const next of [own, ...loop.next]) {
        next.leave(this.depth);
        next.temporaries = enter.temporaries;
      }
      enter.become([enter.copy(), own, ...loop.next]);
    }
    this.loops.pop();
    for (const end of loop.ends) {
      end.leave(this.depth);
      Object.assign(end, { temporaries: enter.temporaries, kept: enter.kept });
    }
    state.become(loop.ends);
    return together(loop.values);
  }

  value(state, node) {
    if (!node) return NOTHING;
    const { kind, children } = node;
    const first = children[0];
    switch (kind) {
      case "identifier":
      case "self": {
        const [id, one] = state.find(node.text) ?? [];
        if (!one) return NOTHING;
        this.used.add(id);
        return { app: one.app, holds: one.holds, futures: one.futures, place: id };
      }
      case "shorthand_field_initializer":
      case "field_initializer":
      case "base_field_initializer":
        return children.length ? this.moved(state, children.at(-1)) : NOTHING;
      case "expression_statement":
      case "parenthesized_expression":
      case "try_expression":
      case "unsafe_block":
      case "const_block":
      case "else_clause":
      case "type_cast_expression":
        return first ? this.value(state, first) : NOTHING;
      case "reference_expression":
      case "unary_expression": {
        if (node.text.startsWith("*")) return this.value(state, first);
        const { app, futures, holds, place } = this.value(state, children.at(-1));
        if (holds && !place) state.temporaries += 1;
        return { app, holds: false, futures, borrowed: true };
      }
      case "field_expression":
      case "index_expression": {
        const values = children.filter((child) => child.kind !== "field_identifier").map((child) => this.value(state, child));
        if (/^\(*(?:\(|\[|(?:\w+::)*[A-Z]\w*\s*\{)/.test(node.text) && !values[0].place && values[0].holds) return values[0];
        if (values.some((value) => value.holds && !value.place)) state.temporaries += 1;
        return NOTHING;
      }
      case "tuple_expression": {
        const parts = this.each(state, children);
        const at = places(node);
        return { ...together(parts), parts: Object.assign([], Object.fromEntries(parts.map((part, index) => [at[index], part]))) };
      }
      case "array_expression":
      case "struct_expression":
      case "field_initializer_list":
        return together(this.each(state, children.filter((child) => child.kind !== "scoped_identifier")));
      case "call_expression": return this.call(state, node);
      case "macro_invocation": return this.macro(state, node);
      case "await_expression": return this.wait(state, this.moved(state, first));
      case "async_block": return this.inner(state, children.at(-1), /^async\s+move\b/.test(node.text), null, true);
      case "closure_expression": {
        const isFuture = /^(?:static\s+)?async\b/.test(node.text);
        const body = children.findLast((child) => child.kind !== "closure_parameters");
        const value = this.inner(state, body, /^[^|]*\bmove\b/.test(node.text), first?.kind === "closure_parameters" ? first : null, isFuture);
        return isFuture ? value : { ...value, closure: node };
      }
      case "let_declaration": return this.letIn(state, node);
      case "let_condition": {
        const value = this.value(state, children.at(-1));
        this.match(state, first, value);
        return NOTHING;
      }
      case "assignment_expression": {
        const given = this.moved(state, children.find((child) => /=\s*$/.test(child.before)));
        const root = flat(first).find((child) => child.kind === "identifier" || child.kind === "self");
        const [id, one] = (root && state.find(root.text)) || [];
        if (!one) return NOTHING;
        this.used.add(id);
        Object.assign(one, first.kind === "identifier" ? given : { holds: one.holds || (one.owned && given.holds) });
        return NOTHING;
      }
      case "binary_expression":
        if (/&&|\|\|/.test(children[1]?.before)) state.become([...this.condition(state, node), state.copy()]);
        else children.forEach((child) => this.value(state, child));
        return NOTHING;
      case "block": return this.block(state, node);
      case "if_expression": return this.ifElse(state, node);
      case "match_expression": return this.arms(state, node);
      case "while_expression":
        return this.loop(state, node, (own, loop) => {
          const condition = children.at(-2)?.kind === "label" ? undefined : children.at(-2);
          const before = own.temporaries;
          const failed = this.condition(own, condition);
          if (!/\blet\b/.test(condition?.text)) own.temporaries = before;
          if (condition) loop.ends.push(...failed);
        });
      case "for_expression":
        return this.scoped(state, () => {
          const pattern = children.find((child) => /\bfor\s*$/.test(child.before));
          const items = this.moved(state, children.find((child) => /\bin\s*$/.test(child.before)));
          if (items.holds) this.bind(state, "the list", items);
          return this.loop(state, node, (own, loop) => {
            loop.ends.push(own.copy());
            if (pattern) this.match(own, pattern, { ...items, parts: undefined });
          });
        });
      case "loop_expression": return this.loop(state, node, () => {});
      case "break_expression":
      case "continue_expression": {
        const value = children.length && children.at(-1).kind !== "label" ? this.moved(state, children.at(-1)) : NOTHING;
        const label = /^\w+\s+'(\w+)/.exec(node.text)?.[1];
        const loop = this.loops.findLast((one) => label ? one.label === label : !one.isBlock);
        if (kind === "continue_expression") loop?.next.push(state.copy());
        else {
          loop?.ends.push(state.copy());
          loop?.values.push(value);
        }
        state.dead = true;
        return NOTHING;
      }
      case "return_expression":
        if (first) this.returned.push(this.moved(state, first));
        state.dead = true;
        return NOTHING;
      case "function_item":
      case "impl_item":
      case "scoped_identifier":
      case "label":
      case "type_arguments":
        return NOTHING;
      default:
        children.forEach((child) => this.value(state, child));
        return NOTHING;
    }
  }

  letIn(state, node) {
    const [pattern] = node.children.filter((child) => !/[:=]|\belse\b/.test(child.before));
    const given = node.children.find((child) => /=\s*$/.test(child.before));
    const otherwise = node.children.find((child) => /\belse\s*$/.test(child.before));
    const isIgnored = /^let\s+_\s*[:=;]/.test(node.text);
    const value = given ? this.value(state, given) : NOTHING;
    if (otherwise) {
      const own = state.copy();
      own.temporaries = own.kept;
      this.block(own, otherwise);
    }
    if (!isIgnored && pattern) this.match(state, pattern, value);
    return NOTHING;
  }

  condition(state, node) {
    const joined = node?.kind === "binary_expression" && node.children[1]?.before;
    if (node?.kind === "let_chain" || /&&/.test(joined)) return node.children.flatMap((part) => this.condition(state, part));
    if (/\|\|/.test(joined)) {
      const failed = this.condition(state, node.children[0]);
      const met = state.copy();
      state.become(failed);
      const both = this.condition(state, node.children[1]);
      state.become([met, state.copy()]);
      return both;
    }
    if (node?.kind === "parenthesized_expression") return this.condition(state, node.children[0]);
    if (node?.kind === "unary_expression" && node.text.startsWith("!")) {
      const met = this.condition(state, node.children[0]);
      const failed = state.copy();
      state.become(met);
      return [failed];
    }
    this.value(state, node);
    return [state.copy()];
  }

  ifElse(state, node) {
    const then = node.children.findLast((child) => child.kind === "block");
    const otherwise = node.children.find((child) => child.kind === "else_clause");
    const condition = node.children[0] === then ? undefined : node.children[0];
    return this.scoped(state, () => {
      const before = state.temporaries;
      const isLet = /\blet\b/.test(condition?.text);
      const failed = this.condition(state, condition);
      return this.branch(state, [
        (own) => {
          if (!isLet) own.temporaries = before;
          return this.moved(own, then);
        },
        (own) => {
          own.become(failed);
          own.temporaries = before;
          own.leave(this.depth - 1);
          return this.moved(own, otherwise);
        },
      ]);
    });
  }

  arms(state, node) {
    const value = node.children.length > 1 ? this.value(state, node.children[0]) : NOTHING;
    const arms = node.children.at(-1).children.filter((child) => child.kind === "match_arm");
    return this.branch(state, arms.map((arm, at) => (own) => this.scoped(own, () => {
      const pattern = arm.children[0];
      const result = arm.children.length > 1 ? arm.children.at(-1) : undefined;
      const guard = pattern.children.filter((child) => /\bif\s*$/.test(child.before));
      const given = guard.length ? { ...pattern, children: pattern.children.filter((child) => !guard.includes(child)) } : pattern;
      const isLeft = arms.slice(0, at).every((one) => !/\b(?:Some|Ok)\s*\(/.test(one.children[0].text));
      if (isLeft && value.holds && !value.place && /^_\b/.test(pattern.text)) own.temporaries += 1;
      this.match(own, given, value);
      guard.forEach((condition) => this.value(own, condition));
      return this.moved(own, result);
    })));
  }
}

function inside(node, kind) {
  for (let at = node.parent; at; at = at.parent) if (at.kind === kind) return at;
  return null;
}

function holdersOf(tree) {
  const found = new Map();
  for (const item of flat(tree).filter((node) => node.kind === "function_item")) {
    const body = item.children.at(-1);
    if (body?.kind !== "block") continue;
    const owner = inside(item, "impl_item")?.text ?? "";
    const inApp = /^(?:unsafe\s+)?impl\s+(?:[\w:]+\s+for\s+)?AppCoordinator\b/.test(owner);
    const name = item.children.find((child) => child.kind === "identifier")?.text;
    const isAsync = /\basync\b/.test(item.text.slice(0, item.text.indexOf("fn ")));
    const flow = new Body((at, held) => found.set(at, { fn: name, line: tree.lineOf(at), held: [...new Set(held)] }), inApp);
    const state = new State();
    const add = (as, owned) => flow.bind(state, as, { app: true, holds: owned || isAsync, futures: [] }, owned);
    for (const param of item.children.find((child) => child.kind === "parameters")?.children ?? []) {
      if (param.kind === "self_parameter" || /^(?:mut\s+)?self\s*:/.test(param.text)) {
        if (inApp) add("self", /:\s*Arc</.test(param.text));
        continue;
      }
      const type = /:\s*(&)?[^,]*?\b(?:Arc<\s*)?(?:\w+::)*AppCoordinator\s*>?\s*$/.exec(param.text);
      if (param.kind !== "parameter" || !type || /\bWeak\s*</.test(param.text)) continue;
      const pattern = param.children.find((child) => !child.before.includes(":"));
      for (const { name: as } of pattern ? flow.names(pattern) : [{ name: "argument" }]) add(as, !type[1]);
    }
    flow.moved(state, body);
  }
  return [...found].sort(([a], [b]) => a - b).map(([, one]) => one);
}

export function appHolders(sources) {
  return rustTrees(sources).map((tree, at) => {
    tree.lineOf = (offset) => sources[at].slice(0, offset).split("\n").length;
    return holdersOf(tree);
  });
}
