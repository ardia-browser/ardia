import AppKit
import Foundation

let args = CommandLine.arguments
let input = args[1], heading = args[2], step = args[3], detail = args[4], output = args[5]
let ok = args.count > 6 && args[6] == "ok"
let width: CGFloat = 960, bar: CGFloat = 150, pageHeight: CGFloat = 620
let size = NSSize(width: width, height: bar + pageHeight)
let image = NSImage(size: size)
image.lockFocus()
NSColor(calibratedWhite: 0.1, alpha: 1).setFill()
NSRect(origin: .zero, size: size).fill()
if let page = NSImage(contentsOfFile: input) {
    let scale = min(width / page.size.width, pageHeight / page.size.height)
    let drawn = NSSize(width: page.size.width * scale, height: page.size.height * scale)
    page.draw(in: NSRect(x: (width - drawn.width) / 2, y: (pageHeight - drawn.height) / 2, width: drawn.width, height: drawn.height))
}
func text(_ s: String, _ y: CGFloat, _ size: CGFloat, _ color: NSColor, _ weight: NSFont.Weight) {
    let attrs: [NSAttributedString.Key: Any] = [.font: NSFont.systemFont(ofSize: size, weight: weight), .foregroundColor: color]
    (s as NSString).draw(at: NSPoint(x: 24, y: y), withAttributes: attrs)
}
text(heading, pageHeight + 104, 26, .white, .bold)
text(step, pageHeight + 64, 22, NSColor(calibratedRed: 1, green: 0.85, blue: 0.3, alpha: 1), .semibold)
text(detail, pageHeight + 22, 20, ok ? NSColor(calibratedRed: 0.45, green: 0.95, blue: 0.5, alpha: 1) : NSColor(calibratedWhite: 0.85, alpha: 1), .regular)
image.unlockFocus()
let rep = NSBitmapImageRep(data: image.tiffRepresentation!)!
try! rep.representation(using: .png, properties: [:])!.write(to: URL(fileURLWithPath: output))
