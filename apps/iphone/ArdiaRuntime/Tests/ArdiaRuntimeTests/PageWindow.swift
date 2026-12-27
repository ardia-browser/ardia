import Testing
import UIKit
@testable import ArdiaWeb

final class PageWindow {
  private let window: UIWindow

  init() throws {
    window = try #require((UIWindow.self as NSObject.Type).init() as? UIWindow)
    window.frame = CGRect(x: 0, y: 0, width: 390, height: 844)
    window.isHidden = false
  }

  func show(_ tab: WebTab) throws {
    let view = try #require(tab.webView)
    view.frame = window.bounds
    window.addSubview(view)
    try #require(view.window != nil)
  }

  func close() {
    window.isHidden = true
  }
}
