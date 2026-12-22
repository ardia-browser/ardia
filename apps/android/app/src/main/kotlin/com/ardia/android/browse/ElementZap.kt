package com.ardia.android.browse

data class ZapNode(val tag: String, val id: String = "", val classes: List<String> = emptyList(), val nth: Int = 1, val label: String = "")

object ZapSelector {
    const val LONGEST = 512
    private const val MOST_SEGMENTS = 4
    private const val MOST_CLASSES = 2
    private const val LONGEST_NAME = 64
    private val refused = setOf('{', '}', ';', '<', '>', '\\', '`', '@')
    private val ident = Regex("-?[A-Za-z_][A-Za-z0-9_-]*")
    private val tagName = Regex("[a-z][a-z0-9-]*")
    private val outerTags = setOf("html", "body", "head")

    fun isIdent(name: String): Boolean = name.length <= LONGEST_NAME && ident.matches(name) && !name.startsWith("--")

    fun segment(node: ZapNode): String? {
        val tag = node.tag.lowercase().takeIf { tagName.matches(it) && it !in outerTags } ?: return null
        if (isIdent(node.id)) return "#${node.id}"
        val classes = node.classes.filter(::isIdent).distinct().take(MOST_CLASSES)
        if (classes.isNotEmpty()) return tag + classes.joinToString("") { ".$it" }
        return if (node.nth > 1) "$tag:nth-of-type(${node.nth})" else tag
    }

    fun usable(chain: List<ZapNode>): List<ZapNode> = chain.takeWhile { segment(it) != null }

    fun build(chain: List<ZapNode>, depth: Int): String? {
        val nodes = usable(chain)
        if (depth !in nodes.indices) return null
        val parts = ArrayList<String>()
        for (node in nodes.drop(depth)) {
            val part = segment(node) ?: break
            parts.add(0, part)
            if (part.startsWith("#") || parts.size >= MOST_SEGMENTS) break
        }
        while (parts.isNotEmpty()) {
            val selector = parts.joinToString(" ")
            if (isClean(selector)) return selector
            parts.removeAt(0)
        }
        return null
    }

    fun isClean(selector: String): Boolean {
        val trimmed = selector.trim(' ', '\t', '\n', '\u000c', '\r')
        if (trimmed.isEmpty() || trimmed != selector) return false
        if (trimmed.toByteArray(Charsets.UTF_8).size > LONGEST) return false
        if (!trimmed.all { it == ' ' || it.code in 0x21..0x7e }) return false
        if (trimmed.any { it in refused } || "/*" in trimmed || "*/" in trimmed) return false
        return balanced(trimmed)
    }

    private fun balanced(selector: String): Boolean {
        val open = ArrayDeque<Char>()
        var quote: Char? = null
        for (c in selector) {
            when {
                quote != null -> if (c == quote) quote = null
                c == '"' || c == '\'' -> quote = c
                c == '(' || c == '[' -> open.addLast(c)
                c == ')' -> if (open.removeLastOrNull() != '(') return false
                c == ']' -> if (open.removeLastOrNull() != '[') return false
            }
        }
        return quote == null && open.isEmpty()
    }
}

class ZapSession(val host: String) {
    var chain: List<ZapNode> = emptyList()
        private set
    var depth: Int = 0
        private set

    val selector: String? get() = ZapSelector.build(chain, depth)
    val selectedNode: ZapNode? get() = chain.getOrNull(depth)
    val canWider: Boolean get() = ZapSelector.build(chain, depth + 1) != null
    val canNarrower: Boolean get() = depth > 0 && ZapSelector.build(chain, depth - 1) != null

    fun pick(nodes: List<ZapNode>): String? {
        chain = ZapSelector.usable(nodes)
        depth = 0
        return selector
    }

    fun wider(): String? {
        if (canWider) depth++
        return selector
    }

    fun narrower(): String? {
        if (canNarrower) depth--
        return selector
    }
}

object ZapScripts {
    const val STYLE_ID = "ardia-hidden-elements"
    const val MARKER = "__ardiaZap"

    fun jsString(value: String): String = buildString {
        append('"')
        for (c in value) {
            when {
                c == '"' -> append("\\\"")
                c == '\\' -> append("\\\\")
                c == '\n' -> append("\\n")
                c == '\r' -> append("\\r")
                c.code < 0x20 || c == ' ' || c == ' ' || c == '<' -> append("\\u%04x".format(c.code))
                else -> append(c)
            }
        }
        append('"')
    }

    fun jsArray(values: List<String>): String = values.joinToString(",", "[", "]", transform = ::jsString)

    fun forDocument(url: String, script: String): String =
        "if (window.location.href === ${jsString(url)}) {\n$script\n}"

    fun hide(selectors: List<String>): String = hide(selectors, null)

    fun hideSelection(selector: String, rules: List<String>): String =
        "document.querySelector(${jsString(selector)}) ? (${hide(rules, selector)}) : -1"

    private fun hide(selectors: List<String>, target: String?): String = """
(function (selectors, target) {
  var root = document.documentElement;
  if (!root) return 0;
  var valid = selectors.filter(function (s) { try { document.querySelector(s); document.querySelector(s + " *"); return true; } catch (e) { return false; } });
  var previous = window.__ardiaHiddenSheet;
  if (previous) {
    document.adoptedStyleSheets = document.adoptedStyleSheets.filter(function (sheet) { return sheet !== previous; });
    delete window.__ardiaHiddenSheet;
  }
  var style = document.getElementById("$STYLE_ID");
  if (!valid.length) { if (style) style.remove(); return 0; }
  if (!style) { style = document.createElement("style"); style.id = "$STYLE_ID"; (document.head || root).appendChild(style); }
  style.textContent = valid.map(function (s) {
    return s + "{display:none!important;visibility:hidden!important;opacity:0!important;pointer-events:none!important}\n" +
      s + " *{visibility:hidden!important;pointer-events:none!important}";
  }).join("\n");
  var expectedRules = valid.length * 2;
  var applied = false;
  try { applied = !!(style.sheet && style.sheet.cssRules && style.sheet.cssRules.length === expectedRules); } catch (e) { applied = false; }
  if (!applied) {
    try {
      var sheet = new CSSStyleSheet();
      sheet.replaceSync(style.textContent);
      if (sheet.cssRules.length !== expectedRules) return -1;
      document.adoptedStyleSheets = document.adoptedStyleSheets.concat(sheet);
      window.__ardiaHiddenSheet = sheet;
      style.remove();
    } catch (e) { return -1; }
  }
  var check = target || valid.join(",");
  var matches = document.querySelectorAll(check);
  if (target && !matches.length) return -1;
  for (var i = 0; i < matches.length; i++) {
    var computed = window.getComputedStyle(matches[i]);
    if (computed.display === "none") continue;
    if (computed.display === "contents" || computed.opacity !== "0" || computed.visibility !== "hidden" || computed.pointerEvents !== "none") return -1;
    var stack = matches[i].children ? Array.prototype.slice.call(matches[i].children) : [];
    while (stack.length) {
      var node = stack.pop();
      var child = window.getComputedStyle(node);
      if (child.display === "none") continue;
      if (child.visibility !== "hidden" || child.pointerEvents !== "none") return -1;
      if (node.children) {
        for (var j = 0; j < node.children.length; j++) stack.push(node.children[j]);
      }
    }
  }
  return valid.length;
})(${jsArray(selectors)}${target?.let { ", ${jsString(it)}" }.orEmpty()})
""".trim()

    val picker: String = """
(function () {
  if (window.$MARKER) { window.$MARKER.start(); return true; }
  var active = false, chain = null, outlined = [], picked = null, anchor = null;
  var chainOf = function (el) {
    var out = [];
    for (var node = el; node && node.nodeType === 1 && node !== document.documentElement && out.length < 16; node = node.parentElement) {
      var nth = 1;
      for (var s = node.previousElementSibling; s; s = s.previousElementSibling) if (s.tagName === node.tagName) nth++;
      var label = node.getAttribute("aria-label") || node.getAttribute("alt") || node.getAttribute("title");
      if (!label && out.length < 3 && node.childElementCount <= 4 && !node.isContentEditable) label = node.innerText;
      label = (label || "").slice(0, 100).replace(/\s+/g, " ").trim();
      out.push({ label: label, tag: node.tagName.toLowerCase(), id: node.id || "", classes: Array.prototype.slice.call(node.classList, 0, 8), nth: nth });
    }
    return out;
  };
  var canvas = null, frame = 0, previousRects = [];
  var ensureCanvas = function () {
    if (canvas && canvas.isConnected) return canvas;
    canvas = document.createElement("canvas");
    canvas.style.cssText = "all:initial!important;position:fixed!important;inset:0!important;width:100%!important;height:100%!important;pointer-events:none!important;z-index:2147483647!important";
    canvas.setAttribute("aria-hidden", "true");
    (document.documentElement || document.body).appendChild(canvas);
    return canvas;
  };
  var clipParent = function (el) {
    var position = getComputedStyle(el).position;
    if (position !== "absolute" && position !== "fixed") return el.parentElement;
    for (var p = el.parentElement; p && p !== document.documentElement; p = p.parentElement) {
      var style = getComputedStyle(p);
      if (style.display === "contents") continue;
      if (position === "absolute" && style.position !== "static") return p;
      if (["transform", "translate", "rotate", "scale", "perspective", "filter", "backdropFilter"].some(function (key) {
        return style[key] && style[key] !== "none";
      }) || /layout|paint|strict|content/.test(style.contain) || style.contentVisibility === "auto" ||
          /transform|perspective|filter|translate|rotate|scale/.test(style.willChange)) return p;
    }
    return null;
  };
  var propagatesOverflow = function (body, style) {
    if (body !== document.body || body.parentElement !== document.documentElement) return false;
    var root = getComputedStyle(document.documentElement);
    return root.overflowX === "visible" && root.overflowY === "visible" &&
      root.contain === "none" && style.contain === "none" &&
      (!root.contentVisibility || root.contentVisibility === "visible") &&
      (!style.contentVisibility || style.contentVisibility === "visible");
  };
  var clipFor = function (parent, cache, viewport) {
    if (!parent || parent === document.documentElement) return viewport;
    if (cache.has(parent)) return cache.get(parent);
    var clip = clipFor(clipParent(parent), cache, viewport);
    var style = getComputedStyle(parent);
    var x = style.overflowX !== "visible", y = style.overflowY !== "visible";
    if ((x || y) && !propagatesOverflow(parent, style) && parent.getClientRects().length) {
      var box = parent.getBoundingClientRect();
      var sx = parent.offsetWidth ? box.width / parent.offsetWidth : 1;
      var sy = parent.offsetHeight ? box.height / parent.offsetHeight : 1;
      var left = box.left + parent.clientLeft * sx, top = box.top + parent.clientTop * sy;
      clip = {
        left: x ? Math.max(clip.left, left) : clip.left,
        top: y ? Math.max(clip.top, top) : clip.top,
        right: x ? Math.min(clip.right, left + parent.clientWidth * sx) : clip.right,
        bottom: y ? Math.min(clip.bottom, top + parent.clientHeight * sy) : clip.bottom
      };
    }
    cache.set(parent, clip);
    return clip;
  };
  var paint = function () {
    frame = 0;
    if (!outlined.length) { if (canvas) { canvas.remove(); canvas = null; } return; }
    frame = requestAnimationFrame(paint);
    var c = ensureCanvas();
    var w = innerWidth, h = innerHeight;
    if (!w || !h) return;
    var scale = Math.min(devicePixelRatio || 1, 2, 4096 / Math.max(w, h));
    var cw = Math.round(w * scale), ch = Math.round(h * scale);
    var resized = c.width !== cw || c.height !== ch;
    if (resized) { c.width = cw; c.height = ch; }
    var clips = new Map(), viewport = {left:0, top:0, right:w, bottom:h};
    var rects = outlined.map(function (el) {
      return {box:el.getBoundingClientRect(), clip:clipFor(clipParent(el), clips, viewport)};
    });
    var changed = rects.some(function (r, i) {
      var last = previousRects[i];
      return !last || last.box.x !== r.box.x || last.box.y !== r.box.y ||
        last.box.width !== r.box.width || last.box.height !== r.box.height ||
        last.clip.left !== r.clip.left || last.clip.top !== r.clip.top ||
        last.clip.right !== r.clip.right || last.clip.bottom !== r.clip.bottom;
    });
    if (!resized && !changed) return;
    previousRects = rects;
    var ctx = c.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(scale, 0, 0, scale, 0, 0);
    ctx.clearRect(0, 0, w, h);
    for (var i = 0; i < outlined.length; i++) {
      var r = rects[i].box, clip = rects[i].clip;
      if (r.width < 2 || r.height < 2 || clip.right <= clip.left || clip.bottom <= clip.top ||
          r.bottom <= clip.top || r.top >= clip.bottom || r.right <= clip.left || r.left >= clip.right) continue;
      var pad = 2;
      var x = r.left - pad, y = r.top - pad, rw = r.width + pad * 2, rh = r.height + pad * 2;
      var rad = Math.min(14, Math.max(6, Math.min(rw, rh) * 0.22));
      ctx.save();
      ctx.beginPath();
      ctx.rect(clip.left, clip.top, clip.right - clip.left, clip.bottom - clip.top);
      ctx.clip();
      ctx.beginPath();
      if (ctx.roundRect) ctx.roundRect(x, y, rw, rh, rad); else ctx.rect(x, y, rw, rh);
      ctx.fillStyle = "rgba(71, 127, 234, 0.05)";
      ctx.fill();
      ctx.shadowColor = "rgba(71, 127, 234, 0.22)";
      ctx.shadowBlur = 8;
      ctx.strokeStyle = "#477fea";
      ctx.lineWidth = 2.5;
      ctx.stroke();
      ctx.restore();
    }
  };
  var unmark = function () {
    outlined = []; previousRects = []; anchor = null;
    if (frame) { cancelAnimationFrame(frame); frame = 0; }
    if (canvas) { canvas.remove(); canvas = null; }
  };
  var stop = function (e) { if (!active) return; e.preventDefault(); e.stopPropagation(); if (e.stopImmediatePropagation) e.stopImmediatePropagation(); };
  var tap = function (e) { if (!active) return; stop(e); var target = e.target && e.target.nodeType === 1 ? e.target : e.target && e.target.parentElement; if (!target) return; picked = target; chain = chainOf(target); };
  window.addEventListener("click", tap, true);
  window.addEventListener("submit", stop, true);
  window.$MARKER = {
    start: function () { active = true; chain = null; picked = null; unmark(); },
    stop: function () {
      if (this.particles) { this.particles.remove(); this.particles = null; }
      active = false; chain = null; picked = null; unmark();
    },
    poll: function () {
      var result = chain ? { chain: chain } : null;
      chain = null;
      return result;
    },
    clear: function () {
      chain = null;
      picked = null;
      unmark();
    },
    focus: function (el) {
      if (outlined.indexOf(el) < 0) {
        if (outlined.length >= 64) outlined.pop();
        outlined.push(el);
        previousRects = [];
      }
    },
    takeSelection: function () {
      var nodes = active && picked ? outlined.slice() : [];
      unmark();
      return nodes;
    },
    mark: function (selector, depth) {
      unmark();
      if (!selector) return 0;
      var found;
      try { found = document.querySelectorAll(selector); } catch (e) { return 0; }
      anchor = depth == null ? null : picked;
      for (var d = 0; anchor && d < depth; d++) anchor = anchor.parentElement;
      if (anchor && !anchor.matches(selector)) anchor = null;
      for (var i = 0; i < found.length && i < 64; i++) {
        var el = i === 63 && anchor && Array.prototype.indexOf.call(found, anchor) >= 64 ? anchor : found[i];
        outlined.push(el);
      }
      paint();
      return found.length;
    },
  };
  window.$MARKER.start();
  return true;
})()
""".trim()

    const val POLL = "window.$MARKER ? window.$MARKER.poll() : null"
    const val CLEAR = "window.$MARKER && window.$MARKER.clear()"
    const val STOP = "window.$MARKER && window.$MARKER.stop()"

    fun mark(selector: String?): String = "window.$MARKER ? window.$MARKER.mark(${jsString(selector.orEmpty())}) : 0"

    fun focus(selector: String, reduced: Boolean): String = """
(function (selector) {
  var nodes = document.querySelectorAll(selector);
  for (var i = 0; i < nodes.length; i++) {
    if (!nodes[i].getClientRects().length) continue;
    window.$MARKER?.focus(nodes[i]);
    nodes[i].scrollIntoView({block:"center", inline:"nearest", behavior:$reduced ? "instant" : "smooth"});
    return 1;
  }
  return 0;
})(${jsString(selector)})
""".trim()

    fun markSelection(selector: String, depth: Int): String =
        "window.$MARKER ? window.$MARKER.mark(${jsString(selector)}, $depth) : 0"

    val dissolve: String = """
(function () {
  var picker = window.$MARKER;
  if (!picker || !picker.takeSelection) return 0;
  var found = picker.takeSelection();
  if (window.matchMedia && window.matchMedia("(prefers-reduced-motion: reduce)").matches) return 0;
  if (!found || !found.length) return 0;
  var vw = window.innerWidth || 1, vh = window.innerHeight || 1;
  var dpr = Math.min(window.devicePixelRatio || 1, 3);
  var rects = [];
  var parseColor = function (val) {
    if (!val || val === "transparent" || val === "rgba(0, 0, 0, 0)") return null;
    var m = val.match(/rgba?\((\d+),\s*(\d+),\s*(\d+)(?:,\s*([\d.]+))?\)/);
    if (!m) return null;
    if (m[4] !== undefined && parseFloat(m[4]) < 0.08) return null;
    return [parseInt(m[1], 10), parseInt(m[2], 10), parseInt(m[3], 10)];
  };
  for (var i = 0; i < found.length && rects.length < 16; i++) {
    var el = found[i];
    var r = el.getBoundingClientRect();
    if (r.width < 2 || r.height < 2) continue;
    var left = Math.max(0, r.left), top = Math.max(0, r.top);
    var right = Math.min(vw, r.right), bottom = Math.min(vh, r.bottom);
    if (right <= left || bottom <= top) continue;
    var cs = window.getComputedStyle ? window.getComputedStyle(el) : null;
    var palette = [];
    if (cs) {
      var bg = parseColor(cs.backgroundColor);
      var fg = parseColor(cs.color);
      var bd = parseColor(cs.borderTopColor);
      if (bg) palette.push(bg);
      if (fg) palette.push(fg);
      if (bd) palette.push(bd);
    }
    if (!palette.length) palette.push([180, 185, 195], [120, 128, 140]);
    palette.push([245, 247, 252]);
    rects.push({ left: left, top: top, width: right - left, height: bottom - top, palette: palette });
    if (cs && el.animate) {
      el.animate([{opacity:cs.opacity, transform:cs.transform}, {opacity:0, transform:"scale(0.97)", offset:0.7},
        {opacity:0, transform:"scale(0.97)"}], {duration:150, easing:"ease-out"});
    }
  }
  if (!rects.length) return 0;
  var canvas = document.createElement("canvas");
  canvas.width = Math.round(vw * dpr);
  canvas.height = Math.round(vh * dpr);
  canvas.style.cssText = "position:fixed;left:0;top:0;width:100vw;height:100vh;pointer-events:none;z-index:2147483647;";
  (document.body || document.documentElement).appendChild(canvas);
  var ctx = canvas.getContext("2d");
  if (!ctx) { canvas.remove(); return 0; }
  ctx.scale(dpr, dpr);
  var particles = [];
  var totalArea = 0;
  for (var a = 0; a < rects.length; a++) totalArea += rects[a].width * rects[a].height;
  var budget = Math.min(260, Math.max(70, Math.round(totalArea / 420)));
  for (var j = 0; j < rects.length; j++) {
    var box = rects[j];
    var share = Math.max(18, Math.round(budget * (box.width * box.height) / Math.max(totalArea, 1)));
    for (var k = 0; k < share; k++) {
      var rx = Math.random(), ry = Math.random();
      var x = box.left + rx * box.width;
      var y = box.top + ry * box.height;
      var c = box.palette[Math.floor(Math.random() * box.palette.length)];
      var jitter = Math.round((Math.random() - 0.5) * 28);
      var cr = Math.max(0, Math.min(255, c[0] + jitter));
      var cg = Math.max(0, Math.min(255, c[1] + jitter));
      var cb = Math.max(0, Math.min(255, c[2] + jitter));
      var angle = -Math.PI * 0.5 + (Math.random() - 0.35) * 1.45;
      var speed = 28 + Math.random() * 115;
      particles.push({
        x: x,
        y: y,
        vx: Math.cos(angle) * speed + (rx - 0.3) * 42,
        vy: Math.sin(angle) * speed - 18,
        size: 3.0 + Math.random() * 4.0,
        delay: rx * 0.095 + Math.random() * 0.045,
        life: 0.38 + Math.random() * 0.26,
        color: "rgb(" + cr + "," + cg + "," + cb + ")",
        shape: Math.floor(Math.random() * 6),
        rot: Math.random() * Math.PI * 2,
        spin: (Math.random() - 0.5) * 7.5,
      });
    }
  }
  var drawShape = function (c, kind, r) {
    c.beginPath();
    if (kind === 0) {
      var k = r * 0.38;
      c.moveTo(0, -r);
      c.quadraticCurveTo(k, -k, r, 0);
      c.quadraticCurveTo(k, k, 0, r);
      c.quadraticCurveTo(-k, k, -r, 0);
      c.quadraticCurveTo(-k, -k, 0, -r);
      c.closePath();
    } else if (kind === 1) {
      var s = r * 0.85, cr2 = r * 0.36;
      c.moveTo(-s + cr2, -s);
      c.lineTo(s - cr2, -s);
      c.quadraticCurveTo(s, -s, s, -s + cr2);
      c.lineTo(s, s - cr2);
      c.quadraticCurveTo(s, s, s - cr2, s);
      c.lineTo(-s + cr2, s);
      c.quadraticCurveTo(-s, s, -s, s - cr2);
      c.lineTo(-s, -s + cr2);
      c.quadraticCurveTo(-s, -s, -s + cr2, -s);
      c.closePath();
    } else if (kind === 2) {
      var hw = r * 1.15, hh = r * 0.52;
      c.moveTo(-hw + hh, -hh);
      c.lineTo(hw - hh, -hh);
      c.arc(hw - hh, 0, hh, -Math.PI * 0.5, Math.PI * 0.5);
      c.lineTo(-hw + hh, hh);
      c.arc(-hw + hh, 0, hh, Math.PI * 0.5, Math.PI * 1.5);
      c.closePath();
    } else if (kind === 3) {
      var pr = r * 0.54, po = r * 0.42;
      c.arc(0, -po, pr, 0, Math.PI * 2);
      c.arc(po, 0, pr, 0, Math.PI * 2);
      c.arc(0, po, pr, 0, Math.PI * 2);
      c.arc(-po, 0, pr, 0, Math.PI * 2);
    } else if (kind === 4) {
      var steps = 24;
      for (var n = 0; n <= steps; n++) {
        var ang = (n / steps) * Math.PI * 2;
        var rad = r * (0.84 + 0.22 * Math.cos(ang * 6));
        var px = Math.cos(ang) * rad, py = Math.sin(ang) * rad;
        if (n === 0) c.moveTo(px, py); else c.lineTo(px, py);
      }
      c.closePath();
    } else {
      var a1 = r * 0.95, a2 = r * 0.34;
      c.moveTo(0, -a1);
      c.quadraticCurveTo(a2, -a2, a1 * 0.86, a1 * 0.5);
      c.quadraticCurveTo(0, a2 * 1.4, -a1 * 0.86, a1 * 0.5);
      c.quadraticCurveTo(-a2, -a2, 0, -a1);
      c.closePath();
    }
    c.fill();
  };
  if (picker.particles) picker.particles.remove();
  picker.particles = canvas;
  var start = performance.now();
  var prev = start;
  var frame = function (now) {
    if (picker.particles !== canvas) return;
    var elapsed = (now - start) / 1000;
    var dt = Math.min(0.04, (now - prev) / 1000);
    prev = now;
    ctx.clearRect(0, 0, vw, vh);
    var alive = 0;
    for (var p = 0; p < particles.length; p++) {
      var pt = particles[p];
      var age = elapsed - pt.delay;
      if (age < 0) {
        alive++;
        ctx.save();
        ctx.globalAlpha = 0.85;
        ctx.fillStyle = pt.color;
        ctx.translate(pt.x, pt.y);
        ctx.rotate(pt.rot);
        drawShape(ctx, pt.shape, pt.size * 0.55);
        ctx.restore();
        continue;
      }
      var t = age / pt.life;
      if (t >= 1) continue;
      alive++;
      pt.vx *= 0.96;
      pt.vy = pt.vy * 0.96 - 18 * dt;
      pt.x += pt.vx * dt + Math.sin(age * 11 + pt.spin) * 14 * dt;
      pt.y += pt.vy * dt;
      var alpha = (1 - t) * (1 - t);
      var sz = pt.size * (1 - t * 0.52);
      ctx.save();
      ctx.globalAlpha = alpha;
      ctx.fillStyle = pt.color;
      ctx.translate(pt.x, pt.y);
      ctx.rotate(pt.rot + pt.spin * age);
      drawShape(ctx, pt.shape, sz * 0.65);
      ctx.restore();
    }
    ctx.globalAlpha = 1;
    if (alive > 0 && elapsed < 0.9) {
      requestAnimationFrame(frame);
    } else {
      canvas.remove();
      picker.particles = null;
    }
  };
  requestAnimationFrame(frame);
  return particles.length;
})()
""".trim()
}
