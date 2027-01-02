import ArdiaDesign
import Foundation

nonisolated enum PageSurfaceScript {
  static func source(isLoading: Bool) -> String { (isLoading ? PageScripts.paintedFrames : PageScripts.nextFrames) + "\n" + measure }

  private static let measure = #"""
    const root = document.documentElement;
    const screenHeight = document.compatMode === "CSS1Compat" ? root.clientHeight : innerHeight;
    const touchable = new CSSStyleSheet();
    touchable.replaceSync("* { pointer-events: auto !important }");
    const sheets = [...document.adoptedStyleSheets];
    document.adoptedStyleSheets = [...sheets, touchable];
    const hit = document.elementsFromPoint(root.clientWidth / 2, screenHeight / 2);
    document.adoptedStyleSheets = sheets;
    const layers = hit.filter((element) => {
      const { left, right, height } = element.getBoundingClientRect();
      return left <= 0 && right >= root.clientWidth && height >= screenHeight && element.checkVisibility({ opacityProperty: true });
    });
    const context = Object.assign(document.createElement("canvas"), { width: 1, height: 1 }).getContext("2d");
    for (const element of new Set([root, document.body ?? root, ...layers.reverse()])) {
      const { backgroundColor, backgroundImage } = getComputedStyle(element);
      if (backgroundImage !== "none") context.clearRect(0, 0, 1, 1);
      if (backgroundImage.includes("gradient(")) continue;
      context.fillStyle = "transparent";
      context.fillStyle = backgroundColor;
      context.fillRect(0, 0, 1, 1);
    }
    const [red, green, blue, alpha] = context.getImageData(0, 0, 1, 1).data;
    return alpha > 127 ? [red, green, blue] : null;
    """#

  static func color(_ answer: Any?) -> RGB? {
    guard let channels = answer as? [Double], channels.count == 3 else { return nil }
    return RGB(red: channels[0] / 255, green: channels[1] / 255, blue: channels[2] / 255).clamped
  }
}
