import ArdiaDesign
import Foundation

nonisolated enum PageSurfaceScript {
  static let source = #"""
    const canvas = Object.assign(document.createElement("canvas"), { width: 1, height: 1 });
    const context = canvas.getContext("2d");
    const root = document.documentElement;
    const painted = (element) => {
      context.clearRect(0, 0, 1, 1);
      context.fillStyle = "transparent";
      context.fillStyle = getComputedStyle(element).backgroundColor;
      context.fillRect(0, 0, 1, 1);
      const [red, green, blue, alpha] = context.getImageData(0, 0, 1, 1).data;
      return alpha > 127 ? [red, green, blue] : null;
    };
    const fillsScreen = (element) => {
      const { width, height } = element.getBoundingClientRect();
      return width >= root.clientWidth && height >= root.clientHeight && !/fixed|absolute/.test(getComputedStyle(element).position);
    };
    let color = null;
    let element = root;
    for (let depth = 0; element && depth < 12; depth++) {
      color = painted(element) ?? color;
      element = element === root ? document.body : Array.prototype.find.call(element.children, fillsScreen);
    }
    return color;
    """#

  static func color(_ answer: Any?) -> RGB? {
    guard let channels = answer as? [Double], channels.count == 3 else { return nil }
    return RGB(red: channels[0] / 255, green: channels[1] / 255, blue: channels[2] / 255).clamped
  }
}
