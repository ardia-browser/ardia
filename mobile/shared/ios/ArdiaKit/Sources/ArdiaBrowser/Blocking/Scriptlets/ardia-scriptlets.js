((table) => {
  const hostname = location.hostname;
  if (!hostname) return;
  const regexpTest = RegExp.prototype.test;
  const reflectApply = Reflect.apply;
  const arrayFrom = Array.from;
  const reflectConstruct = Reflect.construct;
  const ProxyType = Proxy;
  const matches = (pattern, text) => reflectApply(regexpTest, pattern, [text]);
  const wholeNumber = /^-?\d+$/;
  const suffixes = [];
  for (let rest = hostname; rest.includes("."); rest = rest.slice(rest.indexOf(".") + 1)) suffixes.push(rest);
  const pick = (map) => suffixes.flatMap((host) => map[host] || []).map((at) => table.bodies[at]).filter(Array.isArray);
  const excepted = new Set(pick(table.exceptions || {}).map((body) => JSON.stringify(body)));
  if (excepted.has("[]")) return;
  const chosen = new Map();
  for (const body of pick(table.hosts || {})) {
    const key = JSON.stringify(body);
    if (!excepted.has(key)) chosen.set(key, body);
  }
  if (!chosen.size) return;

  const braceQuantifier = /\{(\d+)(,(\d*))?\}/y;
  const leadingZeros = /^0+(?=\d)/;
  const repeatsAGroupThatVaries = (source, unicode) => {
    const outer = [];
    let varies = false;
    const quantifierAt = (at) => {
      const c = source[at];
      let found;
      let end = at + 1;
      if (c === "*" || c === "+") found = { repeats: true, varies: true };
      else if (c === "?") found = { repeats: false, varies: true };
      else if (c === "{") {
        braceQuantifier.lastIndex = at;
        const brace = braceQuantifier.exec(source);
        if (!brace) return null;
        end = braceQuantifier.lastIndex;
        const least = brace[1].replace(leadingZeros, "");
        const most = brace[2] === undefined ? least : brace[3] === "" ? null : brace[3].replace(leadingZeros, "");
        found = { repeats: most === null || (most !== "0" && most !== "1"), varies: most !== least };
      } else return null;
      found.end = source[end] === "?" ? end + 1 : end;
      return found;
    };
    const skipBraces = (at) => {
      while (at < source.length && source[at] !== "}") at += source[at] === "\\" ? 2 : 1;
      return at;
    };
    for (let i = 0; i < source.length; i++) {
      const c = source[i];
      if (c === "\\") {
        const escaped = source[++i];
        if ((escaped >= "1" && escaped <= "9") || escaped === "k") varies = true;
        if (unicode && "pPu".includes(escaped) && source[i + 1] === "{") i = skipBraces(i + 1);
      } else if (c === "[") {
        while (++i < source.length && source[i] !== "]") {
          if (source[i] === "\\") i = unicode && "pPu".includes(source[i + 1]) && source[i + 2] === "{" ? skipBraces(i + 2) : i + 1;
        }
      } else if (c === "(") {
        outer.push(varies);
        varies = false;
        if (source[i + 1] === "?") {
          i++;
          if (source[i + 1] === "<" && (source[i + 2] === "=" || source[i + 2] === "!")) i += 2;
          else while (i + 1 < source.length && !":=!>".includes(source[i])) i++;
        }
      } else if (c === ")") {
        const quantifier = quantifierAt(i + 1);
        if (varies && quantifier && quantifier.repeats) return true;
        varies = outer.pop() || varies || (quantifier !== null && quantifier.varies);
        if (quantifier) i = quantifier.end - 1;
      } else if (c === "|") {
        varies = true;
      } else {
        const quantifier = quantifierAt(i);
        if (quantifier) {
          varies = varies || quantifier.varies;
          i = quantifier.end - 1;
        }
      }
    }
    return false;
  };
  const toRegExp = (pattern) => {
    const literal = /^\/(.+)\/([dgimsuvy]*)$/.exec(pattern);
    if (!literal) return new RegExp(pattern.replace(/[.*+?^${}()|[\]\\]/g, "\\$&"));
    const [, source, flags] = literal;
    try {
      new RegExp(source, flags);
    } catch (e) {
      return null;
    }
    if (flags.includes("v") || repeatsAGroupThatVaries(source, flags.includes("u"))) return null;
    return new RegExp(source, flags.replace(/[gy]/g, ""));
  };
  const options = (list) => {
    const out = {};
    for (let i = 0; i + 1 < list.length; i += 2) out[list[i]] = list[i + 1];
    return out;
  };
  const constant = (raw) => {
    switch (raw) {
      case "undefined": case "": return { value: undefined };
      case "false": return { value: false };
      case "true": return { value: true };
      case "null": return { value: null };
      case "''": case "\"\"": case "emptyStr": return { value: "" };
      case "[]": case "emptyArr": return { value: [] };
      case "{}": case "emptyObj": return { value: {} };
      case "noopFunc": return { value: function () {} };
      case "noopArray": return { value: function () { return []; } };
      case "noopObject": return { value: function () { return {}; } };
      case "trueFunc": return { value: function () { return true; } };
      case "falseFunc": return { value: function () { return false; } };
      case "throwFunc": return { value: function () { throw ""; } };
      case "noopPromiseResolve": return { value: function () { return Promise.resolve(""); } };
      case "noopPromiseReject": return { value: function () { return Promise.reject(); } };
      case "NaN": return { value: NaN };
    }
    if (matches(wholeNumber, raw)) return { value: parseInt(raw, 10) };
    if (raw.startsWith("json:") || raw.startsWith("repl:") || raw.startsWith("add:") || (raw.startsWith("{") && raw.endsWith("}"))) return null;
    return { value: raw };
  };
  const argConstant = (raw) => {
    if (raw === "") return { value: "" };
    return constant(raw);
  };
  const owner = (chain) => {
    const parts = chain.split(".");
    const prop = parts.pop();
    let target = globalThis;
    for (const part of parts) {
      target = target == null ? undefined : target[part];
      if (target == null) return null;
    }
    return typeof target[prop] === "function" ? { target, prop } : null;
  };
  const parsePattern = (raw) => {
    if (!raw) return { negated: false, regex: /.*/ };
    const negated = raw.startsWith("!");
    const source = negated ? raw.slice(1) : raw;
    if (!source) return { negated, regex: /.*/ };
    const regex = toRegExp(source);
    return regex === null ? null : { negated, regex };
  };
  const matchesPattern = (compiled, text) => matches(compiled.regex, text) !== compiled.negated;
  const fnToString = Function.prototype.toString;
  const defineProperty = Object.defineProperty;
  const getOwnPropertyDescriptor = Object.getOwnPropertyDescriptor;
  let abortToken = "";
  const getAbortToken = () => {
    if (abortToken) return abortToken;
    abortToken = "ardia-" + Math.random().toString(36).slice(2, 10);
    const prev = globalThis.onerror;
    globalThis.onerror = function (msg, ...rest) {
      if (typeof msg === "string" && msg.includes(abortToken)) return true;
      return typeof prev === "function" ? reflectApply(prev, this, [msg, ...rest]) : false;
    };
    return abortToken;
  };
  const trapChain = (root, parts, index, onLeaf) => {
    const prop = parts[index];
    if (!prop || root == null || (typeof root !== "object" && typeof root !== "function")) return;
    if (index === parts.length - 1) {
      onLeaf(root, prop);
      return;
    }
    let current = root[prop];
    if (current != null && (typeof current === "object" || typeof current === "function")) {
      trapChain(current, parts, index + 1, onLeaf);
      return;
    }
    const desc = getOwnPropertyDescriptor(root, prop);
    if (desc && desc.configurable === false) return;
    defineProperty(root, prop, {
      configurable: true,
      get() { return current; },
      set(next) {
        current = next;
        if (next != null && (typeof next === "object" || typeof next === "function")) {
          trapChain(next, parts, index + 1, onLeaf);
        }
      },
    });
  };
  const defuseTimer = (fnName, needle = "", delayArg = "") => {
    const original = globalThis[fnName];
    if (typeof original !== "function") return;
    const compiled = parsePattern(needle);
    if (!compiled) return;
    const hasDelay = delayArg !== "" && delayArg !== "*";
    const delayNegated = hasDelay && delayArg.startsWith("!");
    const targetDelay = hasDelay ? parseInt(delayNegated ? delayArg.slice(1) : delayArg, 10) : NaN;
    globalThis[fnName] = new ProxyType(original, {
      apply(fn, self, args) {
        const cb = args[0];
        const text = typeof cb === "function" ? reflectApply(fnToString, cb, []) : String(cb);
        const delayMs = Number(args[1] || 0);
        const delayMatch = !hasDelay || ((delayMs === targetDelay) !== delayNegated);
        if (delayMatch && matchesPattern(compiled, text)) return 0;
        return reflectApply(fn, self, args);
      },
    });
  };
  const decoyWindow = () => {
    const noop = function () {};
    const stub = { closed: false, focus: noop, blur: noop, close: noop, postMessage: noop, location: { href: "", replace: noop, assign: noop } };
    return new ProxyType(stub, {
      get(target, prop) {
        if (prop in target) return target[prop];
        return noop;
      },
      set(target, prop, value) {
        target[prop] = value;
        return true;
      },
    });
  };

  const scriptlets = {
    "trusted-replace-argument": (chain = "", position = "", raw = "", ...rest) => {
      if (!chain || !matches(wholeNumber, position)) return;
      const found = owner(chain);
      const replacement = argConstant(raw);
      if (!found || !replacement) return;
      const index = parseInt(position, 10);
      if (rest.length % 2 !== 0) return;
      const extra = options(rest);
      if (Object.keys(extra).some((key) => key !== "condition")) return;
      const condition = extra.condition === undefined ? undefined : toRegExp(extra.condition);
      if (condition === null) return;
      const replaced = (args) => {
        const at = index >= 0 ? index : args.length + index;
        if (at < 0 || at >= args.length) return args;
        const value = args[at];
        if (condition !== undefined && !(typeof value === "string" && matches(condition, value))) return args;
        const out = arrayFrom(args);
        out[at] = replacement.value;
        return out;
      };
      const original = found.target[found.prop];
      found.target[found.prop] = new ProxyType(original, {
        apply(fn, self, args) {
          return reflectApply(fn, self, replaced(args));
        },
        construct(fn, args, target) {
          return reflectConstruct(fn, replaced(args), target);
        },
      });
    },
    "set-constant": (chain = "", raw = "undefined") => {
      if (!chain) return;
      const resolved = constant(raw);
      if (!resolved) return;
      const parts = chain.split(".");
      trapChain(globalThis, parts, 0, (target, prop) => {
        const desc = getOwnPropertyDescriptor(target, prop);
        if (desc && desc.configurable === false) return;
        defineProperty(target, prop, {
          configurable: true,
          get() { return resolved.value; },
          set() {},
        });
      });
    },
    "abort-on-property-read": (chain = "") => {
      if (!chain) return;
      const token = getAbortToken();
      const abort = () => { throw new ReferenceError(token); };
      trapChain(globalThis, chain.split("."), 0, (target, prop) => {
        const desc = getOwnPropertyDescriptor(target, prop);
        if (desc && desc.configurable === false) return;
        defineProperty(target, prop, { configurable: true, get: abort, set() {} });
      });
    },
    "abort-on-property-write": (chain = "") => {
      if (!chain) return;
      const token = getAbortToken();
      const abort = () => { throw new ReferenceError(token); };
      trapChain(globalThis, chain.split("."), 0, (target, prop) => {
        const desc = getOwnPropertyDescriptor(target, prop);
        if (desc && desc.configurable === false) return;
        let held = target[prop];
        defineProperty(target, prop, { configurable: true, get() { return held; }, set: abort });
      });
    },
    "prevent-window-open": (pattern = "", delay = "") => {
      const original = globalThis.open;
      if (typeof original !== "function") return;
      const compiled = parsePattern(pattern);
      if (!compiled) return;
      globalThis.open = new ProxyType(original, {
        apply(fn, self, args) {
          const haystack = arrayFrom(args).map((a) => (a == null ? "" : String(a))).join(" ");
          if (!matchesPattern(compiled, haystack)) return reflectApply(fn, self, args);
          return delay ? decoyWindow() : null;
        },
      });
    },
    "prevent-setTimeout": (needle = "", delay = "") => defuseTimer("setTimeout", needle, delay),
    "prevent-setInterval": (needle = "", delay = "") => defuseTimer("setInterval", needle, delay),
    "prevent-addEventListener": (typePattern = "", listenerPattern = "") => {
      const proto = globalThis.EventTarget ? globalThis.EventTarget.prototype : globalThis;
      const original = proto && proto.addEventListener;
      if (typeof original !== "function") return;
      const typeMatcher = parsePattern(typePattern);
      const listenerMatcher = parsePattern(listenerPattern);
      if (!typeMatcher || !listenerMatcher) return;
      proto.addEventListener = new ProxyType(original, {
        apply(fn, self, args) {
          const eventType = args[0] == null ? "" : String(args[0]);
          const listener = args[1];
          const source = typeof listener === "function" ? reflectApply(fnToString, listener, []) : String(listener);
          if (matchesPattern(typeMatcher, eventType) && matchesPattern(listenerMatcher, source)) return undefined;
          return reflectApply(fn, self, args);
        },
      });
    },
  };

  for (const [name, ...args] of chosen.values()) {
    const run = scriptlets[name];
    if (!run) continue;
    try { run(...args); } catch (e) {}
  }
})
