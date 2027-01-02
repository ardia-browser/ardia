import ArdiaDesign
import Foundation

nonisolated enum PageSurfaceScript {
  static let source = PageScripts.paintedFrames + "\n" + #"""
    const canvas = Object.assign(document.createElement("canvas"), { width: 1, height: 1 });
    const context = canvas.getContext("2d");
    const root = document.documentElement;
    const screenHeight = document.compatMode === "CSS1Compat" ? root.clientHeight : innerHeight;
    const fillsScreen = (element) => {
      const { left, right, top, bottom, height } = element.getBoundingClientRect();
      return left <= 0 && right >= root.clientWidth && height >= screenHeight && top < screenHeight && bottom > 0
        && element.checkVisibility({ visibilityProperty: true, opacityProperty: true });
    };
    let element = root;
    for (let depth = 0; element && depth < 12; depth++) {
      const { backgroundColor, backgroundImage } = getComputedStyle(element);
      if (backgroundImage !== "none") context.clearRect(0, 0, 1, 1);
      context.fillStyle = "transparent";
      context.fillStyle = backgroundColor;
      context.fillRect(0, 0, 1, 1);
      element = element === root ? document.body : Array.prototype.find.call(element.children, fillsScreen);
    }
    const [red, green, blue, alpha] = context.getImageData(0, 0, 1, 1).data;
    return alpha > 127 ? [red, green, blue] : null;
    """#

  static func color(_ answer: Any?) -> RGB? {
    guard let channels = answer as? [Double], channels.count == 3 else { return nil }
    return RGB(red: channels[0] / 255, green: channels[1] / 255, blue: channels[2] / 255).clamped
  }
}
