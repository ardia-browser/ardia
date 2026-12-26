import ArdiaDesign

nonisolated enum EdgeColorScript {
  static let worldName = "ArdiaEdgeColor"
  static let handler = "ardiaEdgeColor"

  static func color(_ body: Any) -> RGB? {
    guard let parts = body as? [Double], parts.count == 3, parts.allSatisfy({ (0...255).contains($0) }) else { return nil }
    return RGB(red: parts[0] / 255, green: parts[1] / 255, blue: parts[2] / 255)
  }

  static func shown(layer: RGB?, nightShade: RGB?) -> RGB? { nightShade ?? layer }

  static let source = #"""
  (() => {
    let last = null;
    let timer = 0;
    const read = () => {
      const root = document.documentElement;
      const canvas = getComputedStyle(root).backgroundColor === 'rgba(0, 0, 0, 0)';
      const width = root.clientWidth, height = root.clientHeight;
      for (const element of document.elementsFromPoint(width / 2, 1)) {
        if (element === root || (element === document.body && canvas)) continue;
        const style = getComputedStyle(element);
        const parts = (style.backgroundColor.match(/^rgba?\(([^)]+)\)$/)?.[1] ?? '').split(/[\s,/]+/).map(Number);
        if (parts.length < 3 || parts.some(Number.isNaN)) return null;
        if ((parts[3] ?? 1) < 1 || Number(style.opacity) < 1) continue;
        const box = element.getBoundingClientRect();
        if (box.left > 1 || box.top > 1 || box.right < width - 1 || box.bottom < height - 1) return null;
        for (let layer = element; layer && layer !== document.body; layer = layer.parentElement) {
          if (getComputedStyle(layer).position === 'fixed') return parts.slice(0, 3);
        }
        return null;
      }
      return null;
    };
    const report = () => {
      timer = 0;
      const color = read();
      if (String(color) === String(last)) return;
      last = color;
      window.webkit.messageHandlers.ardiaEdgeColor.postMessage(color ?? []);
    };
    const check = () => { if (!timer) timer = setTimeout(report, 100); };
    const watch = new MutationObserver(check);
    watch.observe(document.documentElement, { attributes: true, attributeFilter: ['class', 'style'] });
    if (document.body) watch.observe(document.body, { attributes: true, attributeFilter: ['class', 'style'], childList: true });
    for (const type of ['play', 'playing', 'emptied', 'transitionend', 'animationend']) document.addEventListener(type, check, true);
    window.addEventListener('resize', check);
    window.addEventListener('pageshow', () => { last = null; check(); });
    check();
  })();
  """#
}
