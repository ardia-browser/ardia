const KEY = Symbol.for("ardia.historyIndex");
if (!globalThis[KEY]) {
  const MAX_PAGE_BYTES = 240000;
  const MAX_ITEM_BYTES = 16000;
  const MAX_ITEM_DELIVERY = 250000;
  const MAX_ITEMS_KNOWN = 4000;
  const MAX_STEPS = 120000;
  const MAX_DIRTY = 2000;
  const MAX_UNBROKEN = 2000;
  const SLICE_MS = 4;
  const QUIET_MS = 400;
  const LONGEST_SETTLE_MS = 3000;
  const SCROLL_COLLECT_MS = 200;
  const SHORTEST_GAP_MS = 2000;
  const LONGEST_GAP_MS = 30000;
  const CARD_CHARS = 24;
  const TITLE_CHARS = 120;
  const ARTICLE = 'article,[role="article"]';
  const SECRET =
    'input[type="password" i],[autocomplete~="current-password" i],[autocomplete~="new-password" i],[autocomplete~="one-time-code" i],[autocomplete~="cc-number" i],[autocomplete~="cc-csc" i]';
  const PAYMENT = 'iframe[allow*="payment" i],iframe[title*="card number" i]';
  const LOSES_RUNS = (node) => node.nodeType === 3 || (node.nodeType === 1 && INLINE.has(node.localName));
  const SKIPPED = new Set(
    "title script style noscript template svg math textarea input select option datalist iframe object embed canvas audio video head".split(" "),
  );
  const INLINE = new Set(
    "a abbr b bdi bdo cite code data del dfn em font i ins kbd label mark q ruby rb rt s samp small span strong sub sup time tt u var wbr".split(" "),
  );
  const SPACED = /[\s\u0e00-\u0eff\u1000-\u109f\u1780-\u17ff\u3000-\u9fff\uac00-\ud7af]/;
  const COUNT = /^[\d\s.,:+·•|/-]*[KMB万億천만]?$/i;
  const WATCH = {
    childList: true,
    characterData: true,
    subtree: true,
    attributes: true,
    attributeFilter: ["class", "style", "hidden", "open", "aria-hidden", "type", "autocomplete", "href"],
    attributeOldValue: true,
  };
  const PRIVATE = "[hidden],[aria-hidden=true],[contenteditable]:not([contenteditable=false]),[role=textbox]";
  const REVEAL_MS = 1000;
  const RECHECK_MS = 300;
  const MOST_HOLDERS = 32;
  const MOST_REVOKED = 64;
  const MAX_UNSEEN = 4000;
  const MOST_RESTARTS = 5;
  const MAX_DOCUMENT_BYTES = 50000000;
  const LAST_READ_MS = 16;

  const bytesOf = (text) => (/^[\x00-\x7f]*$/.test(text) ? text.length : text.length * 3);
  const route = () => {
    const [base, ...rest] = location.href.split("#");
    const fragment = rest.join("#").split(":~:")[0];
    return fragment.startsWith("!") || fragment.includes("/") ? `${base}#${fragment}` : base;
  };
  const linkOf = (anchor) => {
    const href = anchor && typeof anchor.href === "string" ? anchor.href : "";
    if (!/^https?:/i.test(href)) return null;
    const [base, fragment] = href.split("#");
    return fragment !== undefined && base === location.href.split("#")[0] && !fragment.includes("/") ? null : href;
  };
  const permalinkOf = (item) => {
    const own = (found) => {
      const anchor = found?.closest("a[href]");
      return anchor && anchor.closest(ARTICLE) === item ? linkOf(anchor) : null;
    };
    const url =
      own(item.querySelector("a[href] time")) ??
      own(item.querySelector('a[rel~="bookmark"][href]')) ??
      own(item.querySelector(":is(h1,h2,h3,h4) a[href],a[href] :is(h1,h2,h3,h4)"));
    return url && url.startsWith(`${location.origin}/`) && url.split("#")[0] !== location.href.split("#")[0] ? url : null;
  };

  let observer = null;
  let page = null;
  let items = new Map();
  const sent = new Map();
  let dirty = new Set();
  let everything = true;
  let changedAt = 0;
  let dirtySince = 0;
  let walking = null;
  let collectTimer = 0;
  let deliverTimer = 0;
  let scrolls = 0;
  let gap = SHORTEST_GAP_MS;
  let openAt = 0;
  let waiter = null;
  let waiterTimer = 0;
  const finished = [];
  const delivered = new Set();
  let deliveredBytes = 0;
  const keyOf = new WeakMap();
  let watched = new WeakSet();
  let watching = false;
  let pass = 0;
  let revealTimer = 0;
  let recheckTimer = 0;
  let sweeping = null;
  let heldSince = null;
  const owed = new Set();
  const onceSecret = new Set();
  const frameWatcher = new MutationObserver(() => recheckSoon());
  const homes = new WeakMap();
  const unseenParts = new Set();

  const freshPage = () => ({ url: route(), title: "", runs: new Map(), bytes: 0, version: 0, sent: 0, first: scrolls, secret: false, resumed: false });

  const refused = () => {
    const type = String(document.contentType || "").toLowerCase();
    if (type && type !== "text/html" && type !== "application/xhtml+xml" && type !== "text/plain") return true;
    const entry = performance.getEntriesByType?.("navigation")[0];
    if (entry && entry.responseStatus >= 400 && page.url.split("#")[0] === entry.name.split("#")[0]) return true;
    for (const meta of document.querySelectorAll("meta[http-equiv]")) {
      if (
        String(meta.getAttribute("http-equiv")).toLowerCase() === "cache-control" &&
        String(meta.getAttribute("content")).toLowerCase().includes("no-store")
      )
        return true;
    }
    for (const el of onceSecret) if (!el.isConnected) onceSecret.delete(el);
    return page.secret || onceSecret.size > 0 || asksForSecrets(document);
  };

  const watchFramed = (root) => {
    if (watched.has(root)) return;
    watched.add(root);
    frameWatcher.observe(root, { childList: true, subtree: true, attributes: true, attributeFilter: ["type", "autocomplete"] });
  };

  const asksForSecrets = (root) => {
    if (root.querySelector(SECRET)) return true;
    for (const frame of root.querySelectorAll("iframe")) {
      if (frame.matches(PAYMENT) && frame.checkVisibility() && frame.getAttribute("aria-hidden") !== "true") return true;
      const inside = insideOf(frame);
      if (!inside) continue;
      watchFramed(inside);
      if (asksForSecrets(inside)) return true;
    }
    return false;
  };

  function* sweep() {
    let restarts = 0;
    let steps = 0;
    const whole = { root: document, framed: false };
    const roots = [whole];
    while (roots.length) {
      const { root, framed } = roots.pop();
      const walker = document.createTreeWalker(root, 1);
      for (let el = walker.nextNode(); el; el = walker.nextNode()) {
        const shadow = el.shadowRoot;
        const inside = el.localName === "iframe" ? insideOf(el) : null;
        if (shadow) {
          if (asksForSecrets(shadow)) {
            page.secret = true;
            return;
          }
          if (framed) watchFramed(shadow);
          else if (!watched.has(shadow)) mark(el);
          roots.push({ root: shadow, framed });
        }
        if (inside) roots.push({ root: inside, framed: true });
        if (++steps % 64 || restarts > MOST_RESTARTS) continue;
        yield;
        if (el.isConnected) continue;
        restarts++;
        roots.length = 0;
        roots.push(whole);
        break;
      }
    }
  }

  const sweptWithin = (ms) => {
    const until = performance.now() + ms;
    for (const _ of sweep()) if (performance.now() > until) return false;
    return true;
  };

  const insideOf = (frame) => {
    try {
      return frame.contentDocument;
    } catch {
      return null;
    }
  };

  const forget = (key) => {
    const run = page.runs.get(key);
    if (!run) return;
    page.runs.delete(key);
    page.bytes -= run.bytes;
    page.version++;
  };

  const holds = (node, key) => {
    const held = node?.isConnected ? keyOf.get(node) : null;
    return held?.page === page && held.key === key;
  };

  const release = (node, key) => {
    const run = page.runs.get(key);
    if (!run) return;
    run.nodes = run.nodes.filter((ref) => ref.deref() !== node && holds(ref.deref(), key));
    if (!run.nodes.length) forget(key);
  };

  const drop = (node) => {
    const before = keyOf.get(node);
    const run = before?.page === page ? page.runs.get(before.key) : null;
    if (run?.scrolls === scrolls) release(node, before.key);
    keyOf.delete(node);
  };

  const remember = (text, href, node) => {
    const key = href ? `${text}\n${href}` : text;
    const before = keyOf.get(node);
    const known = before && before.page === page && before.key !== key ? page.runs.get(before.key) : null;
    if (known && (text.startsWith(known.text) || known.scrolls === scrolls)) release(node, before.key);
    keyOf.set(node, { page, key });
    const same = page.runs.get(key);
    if (same) {
      if (before?.page === page && before.key === key) return;
      if (same.nodes.length >= MOST_HOLDERS) same.nodes = same.nodes.filter((ref) => holds(ref.deref(), key)).slice(1 - MOST_HOLDERS);
      same.nodes.push(new WeakRef(node));
      return;
    }
    const bytes = bytesOf(text) + 1;
    if (page.bytes + bytes > MAX_PAGE_BYTES) {
      if (scrolls === page.first || bytes > MAX_PAGE_BYTES) return;
      for (const oldest of page.runs.keys()) {
        forget(oldest);
        if (page.bytes + bytes <= MAX_PAGE_BYTES) break;
      }
    }
    page.runs.set(key, { text, href, bytes, scrolls, pass, nodes: [new WeakRef(node)] });
    page.bytes += bytes;
    page.version++;
  };

  const keepItem = (item) => {
    const known = items.get(item.url) ?? sent.get(item.url);
    const text = item.runs.map((run) => run.text).join(" ");
    const edited = known?.node.deref() === item.node && known.scrolls === scrolls;
    if (known && (known.whole === text || (!edited && known.whole.includes(text)))) return;
    if (!text) {
      if (sent.delete(item.url)) owed.add(item.url);
      items.delete(item.url);
      return;
    }
    items.delete(item.url);
    items.set(item.url, {
      url: item.url,
      source: page.url,
      title: (item.heading || text).slice(0, TITLE_CHARS),
      whole: text,
      node: new WeakRef(item.node),
      scrolls,
      pass,
      runs: item.runs.map(({ text, href }) => (href ? [text, href] : [text])),
    });
    if (items.size > MAX_ITEMS_KNOWN) items.delete(items.keys().next().value);
  };

  const isPrivate = (el) =>
    el.hidden === true ||
    el.getAttribute("aria-hidden") === "true" ||
    el.getAttribute("role") === "textbox" ||
    (el.hasAttribute("contenteditable") && el.getAttribute("contenteditable") !== "false");

  const around = (el, selector) => {
    for (let at = el; at; at = at.getRootNode().host) {
      const found = at.closest(selector);
      if (found) return found;
    }
    return null;
  };

  const noteUnseen = (el) => {
    if (unseenParts.size < MAX_UNSEEN) unseenParts.add(el);
  };

  const neverShown = (root) => {
    for (let at = root; at && !at.isConnected; ) {
      if (at.nodeType === 1 && (isPrivate(at) || at.style?.display === "none" || at.querySelector(SECRET))) return true;
      const home = at.parentNode ?? homes.get(at);
      if (!home) return true;
      if (home.isConnected) return home.nodeType === 1 && (!!around(home, PRIVATE) || unseen(home));
      at = home;
    }
    return false;
  };

  const undrawn = (el) => el.isConnected && !el.checkVisibility();
  const unseen = (el) => el.isConnected && !el.checkVisibility({ visibilityProperty: true });

  const enter = (shadow) => {
    if (asksForSecrets(shadow)) page.secret = true;
    if (watched.has(shadow)) return;
    watched.add(shadow);
    observer.observe(shadow, WATCH);
    shadow.addEventListener("scroll", scrolled, { capture: true, passive: true, signal: life.signal });
  };

  function* walk(root) {
    let steps = 0;
    let parts = [];
    let partsNode = null;
    let partsLink = null;
    let partsItem = null;
    let heading = false;
    let partsSize = 0;
    const flush = () => {
      if (!parts.length) return;
      let text = parts.join("").replace(/\s+/g, " ").trim();
      const [node, item] = [partsNode, partsItem];
      let href = partsLink;
      parts = [];
      partsSize = 0;
      if (!text || (text.length > MAX_UNBROKEN && !SPACED.test(text.slice(0, MAX_UNBROKEN)))) return;
      if (!item) {
        remember(text, href, node);
        return;
      }
      if (COUNT.test(text) || item.bytes >= MAX_ITEM_BYTES) return;
      text = text.slice(0, MAX_ITEM_BYTES - item.bytes);
      if (href && (href === item.url || (text.length < CARD_CHARS && href.startsWith(`${location.origin}/`)))) href = null;
      const last = item.runs.at(-1);
      if (last && last.text === text && last.href === href) return;
      if (heading && !item.heading) item.heading = text;
      item.bytes += bytesOf(text);
      item.runs.push({ text, href });
    };
    if (!root.isConnected && neverShown(root)) return;
    const outer = root.nodeType === 1 ? root : (root.host ?? root.parentElement);
    const blind = !!around(outer, PRIVATE) || (!!outer && undrawn(outer));
    if (blind && outer) noteUnseen(outer);
    const start = linkOf(around(outer, "a[href]"));
    const frames = [{ next: root, only: true, link: start, item: null, block: true, heading: false, owns: null, blind, unseen: blind || (!!outer && unseen(outer)) }];
    while (frames.length) {
      const top = frames[frames.length - 1];
      const node = top.next;
      if (!node) {
        frames.pop();
        if (top.block) flush();
        if (top.owns) keepItem(top.owns);
        continue;
      }
      top.next = top.only ? null : node.nextSibling;
      if (++steps > MAX_STEPS) return;
      if (steps % 32 === 0) yield;
      if (node.nodeType === 3) {
        if (top.blind) continue;
        if (!node.data.trim() && !parts.length) {
          drop(node);
          continue;
        }
        if (top.unseen) continue;
        if (parts.length && (partsLink !== top.link || partsItem !== top.item)) flush();
        if (!parts.length) {
          [partsNode, partsLink, partsItem, heading] = [node, top.link, top.item, top.heading];
        } else {
          drop(node);
        }
        const room = MAX_PAGE_BYTES - partsSize;
        if (room <= 0) continue;
        partsSize += Math.min(room, node.data.length);
        parts.push(node.data.length > room ? node.data.slice(0, room) : node.data);
        continue;
      }
      if (node.nodeType === 11) {
        frames.push({ ...top, next: node.firstChild, only: false, block: true, owns: null });
        continue;
      }
      if (node.nodeType !== 1) continue;
      const name = node.localName;
      if (SKIPPED.has(name)) continue;
      if (node.shadowRoot) enter(node.shadowRoot);
      if (top.blind || isPrivate(node) || undrawn(node)) {
        if (!top.blind) noteUnseen(node);
        const hidden = { ...top, next: node.firstChild, only: false, block: false, owns: null, blind: true, unseen: true };
        frames.push(hidden);
        if (node.shadowRoot) frames.push({ ...hidden, next: node.shadowRoot.firstChild });
        continue;
      }
      if (top.item && (name === "button" || name === "time" || node.getAttribute("role") === "button")) continue;
      const block = !INLINE.has(name);
      if (block || name === "br") flush();
      let { item, link } = top;
      let owns = null;
      if (name === "article" || node.getAttribute("role") === "article") {
        const url = permalinkOf(node);
        if (url) item = owns = { url, node, runs: [], bytes: 0, heading: "" };
      }
      if (name === "a") link = linkOf(node) ?? link;
      const frame = { next: node.firstChild, only: false, link, item, block, heading: top.heading || /^h[1-4]$/.test(name), owns, blind: false, unseen: unseen(node) };
      if (frame.unseen && !top.unseen) noteUnseen(node);
      frames.push(frame);
      if (node.shadowRoot) frames.push({ ...frame, next: node.shadowRoot.firstChild, block: true, owns: null });
    }
    flush();
  }

  const turnPage = () => {
    if (page && page.url === route()) return false;
    if (page) {
      if (walking) dropUnfinished();
      sweeping = null;
      const unsent = page.version !== page.sent || items.size > 0;
      const swept = !unsent || sweptWithin(LAST_READ_MS);
      if (refused()) discardPage();
      else if (swept) settlePage();
      else for (const [url, item] of items) if (item.source === page.url) items.delete(url);
    }
    page = freshPage();
    everything = true;
    walking = null;
    dirty = new Set();
    changedAt = dirtySince = performance.now();
    gap = SHORTEST_GAP_MS;
    openAt = 0;
    return true;
  };

  const dropUnfinished = () => {
    for (const [key, run] of page.runs) if (run.pass === pass) forget(key);
    for (const [url, item] of items) if (item.pass === pass) items.delete(url);
  };

  const discardPage = () => {
    if (delivered.delete(page.url)) owed.add(page.url);
    for (const [url, known] of sent) if (known.source === page.url) sent.delete(url);
    for (const [url, item] of items) if (item.source === page.url) items.delete(url);
    page = { ...freshPage(), first: scrolls };
  };

  const settlePage = () => {
    if (page.version === page.sent) return;
    let unmounted = false;
    for (const [key, run] of page.runs) {
      if (run.nodes.some((ref) => holds(ref.deref(), key))) continue;
      if (scrolls === page.first) forget(key);
      else unmounted = true;
    }
    page.sent = page.version;
    finished.push({
      url: page.url,
      title: page.title,
      keep: unmounted || page.resumed,
      bytes: page.bytes,
      runs: Array.from(page.runs.values(), ({ text, href }) => (href ? [text, href] : [text])),
    });
  };

  const scrolled = (event) => {
    if (!watching || !event.isTrusted) return;
    if (turnPage()) wake();
    scrolls++;
    gap = SHORTEST_GAP_MS;
  };

  const mark = (target) => {
    let el = target.nodeType === 3 ? target.parentNode : target;
    while (el?.nodeType === 1 && INLINE.has(el.localName) && el.parentNode) el = el.parentNode;
    if (!el) return;
    dirty.add(around(el.nodeType === 1 ? el : el.host, ARTICLE) ?? el);
    if (dirty.size <= MAX_DIRTY) return;
    everything = true;
    for (const root of dirty) if (root.isConnected || dirty.size > MAX_DIRTY * 2) dirty.delete(root);
  };

  const changed = (records) => {
    turnPage();
    if (unseenParts.size && records.some((record) => record.type === "attributes")) lookAgainIn(REVEAL_MS);
    const now = performance.now();
    if (records.some((record) => record.type !== "attributes")) {
      if (!dirty.size && !everything) dirtySince = now;
      changedAt = now;
    }
    for (const record of records) {
      if (record.type === "attributes") {
        if (record.attributeName === "href") {
          mark(record.target);
          changedAt = now;
        }
        if (record.attributeName !== "type" && record.attributeName !== "autocomplete") continue;
        if (record.target.matches(SECRET)) page.secret = true;
        if (record.attributeName === "type" && String(record.oldValue).toLowerCase() === "password") onceSecret.add(record.target);
        recheckSoon();
        continue;
      }
      if (record.type === "characterData") mark(record.target);
      for (const node of record.addedNodes) {
        if (node.nodeType === 1 && !page.secret && (node.matches(SECRET) || node.querySelector(SECRET))) page.secret = true;
        if (node.nodeType === 1 || node.nodeType === 3) mark(node);
      }
      if (!record.removedNodes.length) continue;
      page.version++;
      for (const node of record.removedNodes) homes.set(node, record.target);
      const post = record.target.nodeType === 1 && around(record.target, ARTICLE);
      if (post || Array.prototype.some.call(record.removedNodes, LOSES_RUNS)) mark(record.target);
    }
    if (dirty.size || everything) wake();
  };

  const recheckSoon = () => {
    if (watching && !recheckTimer) recheckTimer = setTimeout(recheck, RECHECK_MS);
  };

  const recheck = () => {
    recheckTimer = 0;
    turnPage();
    if (!refused()) return;
    discardPage();
    everything = true;
    if (owed.size) deliver();
  };

  const revealed = () => {
    if (!watching) return;
    if (turnPage()) wake();
    if (unseenParts.size) lookAgainIn(QUIET_MS);
  };

  const lookAgainIn = (ms) => {
    if (!revealTimer) revealTimer = setTimeout(lookAgain, ms);
  };

  const lookAgain = () => {
    revealTimer = 0;
    const now = performance.now();
    for (const el of unseenParts) {
      if (el.isConnected && (isPrivate(el) || unseen(el))) continue;
      unseenParts.delete(el);
      if (!el.isConnected) continue;
      if (!dirty.size && !everything) dirtySince = now;
      changedAt = now;
      mark(el);
    }
    if (dirty.size) wake();
  };

  const idle = (job) =>
    typeof requestIdleCallback === "function" ? requestIdleCallback(job, { timeout: 2000 }) : setTimeout(() => job(null), 30);

  const collectIn = (ms) => {
    clearTimeout(collectTimer);
    collectTimer = setTimeout(step, Math.max(0, ms));
  };

  const deliverIn = (ms) => {
    clearTimeout(deliverTimer);
    deliverTimer = setTimeout(deliver, Math.max(0, ms));
  };

  const wake = () => {
    if (!walking && !collectTimer) collectIn(scrolls > page.first ? SCROLL_COLLECT_MS : QUIET_MS);
  };

  const step = () => {
    collectTimer = 0;
    turnPage();
    if (walking) return;
    if (!everything && !dirty.size) {
      deliver();
      return;
    }
    const now = performance.now();
    const quiet = now - changedAt;
    if (scrolls === page.first) {
      if (quiet < QUIET_MS && now - dirtySince < LONGEST_SETTLE_MS) {
        collectIn(QUIET_MS - quiet);
        return;
      }
      if (now < openAt) {
        collectIn(openAt - now);
        return;
      }
    }
    collect();
  };

  const begin = () => {
    pass++;
    const body = document.body instanceof Element ? document.body : document.documentElement;
    const roots = Array.from(dirty);
    const holders = everything ? (body ? [body] : []) : roots.filter((root) => root.nodeType === 1 && !root.matches(ARTICLE));
    const work = [...holders, ...roots.filter((root) => everything || !holders.includes(root))];
    const walked = (root) => root.isConnected && holders.some((holder) => holder !== root && holder.contains(root));
    dirty = new Set();
    everything = false;
    return (walking = { work, walked, at: 0, walk: null });
  };

  const advance = (mine) => {
    if (!mine.walk) {
      if (mine.at === mine.work.length) return false;
      const root = mine.work[mine.at++];
      if (!mine.walked(root)) mine.walk = walk(root);
      return true;
    }
    if (mine.walk.next().done) mine.walk = null;
    return true;
  };

  const finish = () => {
    walking = null;
    page.title = typeof document.title === "string" ? document.title.slice(0, 512) : "";
  };

  const collectNow = () => {
    const until = performance.now() + LAST_READ_MS;
    while (walking || everything || dirty.size) {
      const mine = walking ?? begin();
      while (advance(mine)) {
        if (performance.now() < until) continue;
        dropUnfinished();
        return;
      }
      finish();
    }
  };

  const collect = () => {
    const mine = begin();
    const slice = (deadline) => {
      if (walking !== mine) return;
      const until = performance.now() + Math.min(SLICE_MS, Math.max(1, deadline?.timeRemaining() ?? SLICE_MS));
      while (performance.now() < until) {
        if (advance(mine)) continue;
        finish();
        step();
        return;
      }
      idle(slice);
    };
    idle(slice);
  };

  const takeItems = () => {
    const taken = [];
    let bytes = 0;
    for (const [url, { whole, node, scrolls: seenAt, pass: _, ...item }] of items) {
      if (bytes && bytes + whole.length > MAX_ITEM_DELIVERY) break;
      bytes += whole.length;
      items.delete(url);
      sent.delete(url);
      sent.set(url, { whole, node, scrolls: seenAt, source: item.source });
      if (sent.size > MAX_ITEMS_KNOWN) sent.delete(sent.keys().next().value);
      taken.push({ ...item, bytes: whole.length });
    }
    return taken;
  };

  const answer = (found) => {
    const resolve = waiter;
    waiter = null;
    clearTimeout(waiterTimer);
    resolve?.(found);
  };

  const deliver = (hurry) => {
    deliverTimer = 0;
    if (!waiter) return;
    const now = performance.now();
    if (hurry !== true && now < openAt) {
      deliverIn(openAt - now);
      return;
    }
    if (hurry === true) {
      sweeping = null;
      if (sweptWithin(LAST_READ_MS)) send();
      return;
    }
    if (sweeping) return;
    const mine = (sweeping = { steps: sweep() });
    const slice = (deadline) => {
      if (sweeping !== mine) return;
      const until = performance.now() + Math.min(SLICE_MS, Math.max(1, deadline?.timeRemaining() ?? SLICE_MS));
      while (performance.now() < until) {
        if (!mine.steps.next().done) continue;
        sweeping = null;
        send();
        return;
      }
      idle(slice);
    };
    idle(slice);
  };

  const send = () => {
    if (!waiter) return;
    const now = performance.now();
    if (refused()) {
      discardPage();
      everything = true;
    } else {
      settlePage();
    }
    for (const done of finished) if (!done.runs.length && !done.title && delivered.delete(done.url)) owed.add(done.url);
    if (owed.size) {
      const revoked = Array.from(owed).slice(0, MOST_REVOKED);
      for (const url of revoked) owed.delete(url);
      answer({ pages: [], items: [], revoked, since: Math.floor(performance.timeOrigin) });
      return;
    }
    const pages = finished.splice(0).filter((done) => done.runs.length || done.title);
    const found = takeItems();
    if (deliveredBytes > MAX_DOCUMENT_BYTES) pages.length = found.length = 0;
    if (!pages.length && !found.length) return;
    for (const done of pages) {
      delivered.add(done.url);
      deliveredBytes += done.bytes;
      delete done.bytes;
    }
    for (const item of found) {
      delivered.add(item.source);
      deliveredBytes += item.bytes;
      delete item.bytes;
    }
    openAt = now + gap;
    gap = Math.min(gap * 2, LONGEST_GAP_MS);
    answer({ pages, items: found });
    if (items.size) deliverIn(openAt - now);
  };

  const watch = () => {
    if (watching) return;
    watching = true;
    watched = new WeakSet();
    everything = true;
    changedAt = dirtySince = performance.now();
    observer.observe(document, WATCH);
  };

  const pause = () => {
    watching = false;
    observer.disconnect();
    clearTimeout(collectTimer);
    clearTimeout(deliverTimer);
    clearTimeout(revealTimer);
    clearTimeout(recheckTimer);
    collectTimer = deliverTimer = revealTimer = recheckTimer = 0;
    frameWatcher.disconnect();
    unseenParts.clear();
    walking = sweeping = null;
    dirty = new Set();
    answer({});
  };

  const forgetAll = () => {
    const resumed = page.resumed || scrolls > page.first;
    page = { ...freshPage(), first: scrolls, resumed };
    items = new Map();
    sent.clear();
    finished.length = 0;
    walking = sweeping = null;
    dirty = new Set();
    everything = true;
    changedAt = dirtySince = performance.now();
  };

  const next = (ms, deletions = 0) => {
    answer({});
    if (page && heldSince !== null && deletions !== heldSince) forgetAll();
    heldSince = deletions;
    return new Promise((resolve) => {
      waiter = resolve;
      waiterTimer = setTimeout(() => answer({}), ms);
      if (document.visibilityState !== "hidden") resume();
    });
  };

  const resume = () => {
    watch();
    turnPage();
    wake();
  };

  const moved = () => {
    if (watching && turnPage()) wake();
  };

  const life = new AbortController();
  const on = (target, type, job) => target?.addEventListener?.(type, job, { capture: true, passive: true, signal: life.signal });
  observer = new MutationObserver(changed);
  on(globalThis, "scroll", scrolled);
  on(globalThis, "click", revealed);
  on(globalThis, "toggle", revealed);
  on(document, "load", (event) => {
    if (event.target.localName === "iframe") recheckSoon();
  });
  on(globalThis, "popstate", moved);
  on(globalThis.navigation, "currententrychange", moved);
  on(document, "visibilitychange", () => {
    if (document.visibilityState !== "hidden") {
      if (waiter) resume();
      return;
    }
    if (!watching) return;
    turnPage();
    if (waiter) collectNow();
    deliver(true);
    pause();
  });
  const stop = () => {
    pause();
    life.abort();
    delete globalThis[KEY];
  };
  globalThis[KEY] = { next, pause, stop };
}
