import Foundation

nonisolated public enum PageTranslationPhase: Hashable, Sendable {
  case original
  case translating
  case translated
}

nonisolated public struct PageTranslationRequest: Hashable, Sendable {
  public let source: String
  public let target: String
  public let attempt: Int
}

nonisolated enum PageTranslationLimits {
  static let nodes = 4000
  static let nodeLength = 4000
  static let total = 400_000
  static let sample = 2000
  static let batch = 40
}

nonisolated enum PageTranslationScripts {
  static let worldName = "ardiaTranslate"

  static let filter = """
    const skipped = "script,style,noscript,textarea,input,select,option,code,pre,kbd,samp,var,svg,math,template,iframe,canvas,[translate='no'],.notranslate,[contenteditable=''],[contenteditable='true']";
    const walker = document.createTreeWalker(document.body || document.documentElement, NodeFilter.SHOW_TEXT, {
      acceptNode(node) {
        const parent = node.parentElement;
        if (!parent || parent.closest(skipped)) return NodeFilter.FILTER_REJECT;
        return /\\p{L}/u.test(node.nodeValue || "") ? NodeFilter.FILTER_ACCEPT : NodeFilter.FILTER_REJECT;
      }
    });
    """

  static let sample = """
    \(filter)
    let text = "";
    while (walker.nextNode() && text.length < limit) text += walker.currentNode.nodeValue.trim() + " ";
    const translated = !!(window.__ardiaTranslate && window.__ardiaTranslate.originals.size);
    return { lang: String(document.documentElement.lang || "").slice(0, 16), sample: text.slice(0, limit), translated };
    """

  static let collect = """
    \(filter)
    const state = window.__ardiaTranslate || (window.__ardiaTranslate = { nodes: [], originals: new Map(), applied: new Map() });
    state.nodes = [];
    const out = [];
    let total = 0;
    while (walker.nextNode() && out.length < maxNodes) {
      const node = walker.currentNode;
      const original = state.originals.has(node) ? state.originals.get(node) : node.nodeValue;
      const text = original.trim();
      if (text.length > maxLength) continue;
      if (total + text.length > maxTotal) break;
      total += text.length;
      state.nodes.push(node);
      out.push(text);
    }
    return out;
    """

  static let apply = """
    const state = window.__ardiaTranslate;
    if (!state) return 0;
    let applied = 0;
    for (const pair of items) {
      const node = state.nodes[pair[0]];
      if (!node || typeof pair[1] !== "string") continue;
      if (!state.originals.has(node)) state.originals.set(node, node.nodeValue);
      const original = state.originals.get(node);
      node.nodeValue = original.match(/^\\s*/)[0] + pair[1] + original.match(/\\s*$/)[0];
      state.applied.set(node, node.nodeValue);
      applied += 1;
    }
    return applied;
    """

  static let restore = """
    const state = window.__ardiaTranslate;
    if (!state) return 0;
    for (const [node, value] of state.originals) {
      if (node.nodeValue === state.applied.get(node)) node.nodeValue = value;
    }
    state.originals = new Map();
    state.applied = new Map();
    return 1;
    """
}
