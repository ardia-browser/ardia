import QuartzCore
import UIKit
import WebKit

@MainActor
final class PageBarEdge {
  static let shared = PageBarEdge()
  static let barIdentifier = "pageBar"

  private weak var bar: UIView?
  private var missedAt: CFTimeInterval = -.infinity

  func bar(near page: UIView) -> UIView? {
    guard let window = page.window else { return nil }
    if let bar, bar.window === window { return bar }
    let now = CACurrentMediaTime()
    guard now - missedAt > 1 else { return nil }
    let found = Self.find(in: window, skipping: page)
    bar = found
    if found == nil { missedAt = now }
    return found
  }

  private static func find(in root: UIView, skipping skipped: UIView) -> UIView? {
    var queue: [UIView] = [root]
    var index = 0
    while index < queue.count {
      let view = queue[index]
      index += 1
      if view.accessibilityIdentifier == barIdentifier { return view }
      for child in view.subviews where child !== skipped { queue.append(child) }
    }
    return nil
  }
}

extension PageView {
  var runsUnderBars: Bool { obscuredInsets != .zero || obscuresSafeTop }

  func applyScrollEdges() {
    guard #available(iOS 26.0, *), let hostedWebView, hostedWebView.superview === self else { return }
    let scrollView = hostedWebView.scrollView
    let soft = UIScrollEdgeEffect.Style.soft
    if scrollView.topEdgeEffect.style !== soft { scrollView.topEdgeEffect.style = soft }
    if scrollView.bottomEdgeEffect.style !== soft { scrollView.bottomEdgeEffect.style = soft }
    guard runsUnderBars, !parked, window != nil, let bar = PageBarEdge.shared.bar(near: self) else { return }
    let container = bar.interactions.lazy.compactMap { $0 as? UIScrollEdgeElementContainerInteraction }.first ?? {
      let made = UIScrollEdgeElementContainerInteraction()
      made.edge = .bottom
      bar.addInteraction(made)
      return made
    }()
    if container.scrollView !== scrollView { container.scrollView = scrollView }
  }
}
