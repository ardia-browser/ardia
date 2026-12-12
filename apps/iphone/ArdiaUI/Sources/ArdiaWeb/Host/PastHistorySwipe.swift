#if canImport(UIKit) && canImport(WebKit)
import UIKit
import WebKit

final class PastHistorySwipe: NSObject, UIGestureRecognizerDelegate {
  private weak var tab: WebTab?
  private weak var view: WKWebView?
  private let recognizer = UIScreenEdgePanGestureRecognizer()
  private let shade = UIView()
  private var isArmed = false

  init(tab: WebTab, view: WKWebView) {
    self.tab = tab
    self.view = view
    super.init()
    recognizer.edges = .left
    recognizer.delegate = self
    recognizer.addTarget(self, action: #selector(moved(_:)))
    view.addGestureRecognizer(recognizer)
    shade.backgroundColor = .black
    shade.isUserInteractionEnabled = false
  }

  func detach() {
    view?.removeGestureRecognizer(recognizer)
    shade.removeFromSuperview()
  }

  func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
    guard let view, let tab, !view.canGoBack, tab.state.failure == nil || !tab.state.canGoBack else { return false }
    let point = recognizer.location(in: view)
    let travel = recognizer.translation(in: view)
    return PastHistorySwipeRules.startsAtEdge(x: Double(point.x - travel.x))
      && PastHistorySwipeRules.decide(dx: Double(travel.x), dy: Double(travel.y)) != .refuse
  }

  func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
    false
  }

  @objc private func moved(_ recognizer: UIScreenEdgePanGestureRecognizer) {
    guard let view, let container = view.superview else { return }
    let distance = max(Double(recognizer.translation(in: container).x), 0)
    let width = Double(container.bounds.width)
    switch recognizer.state {
    case .began:
      isArmed = false
      shade.frame = container.bounds
      shade.alpha = 0
      container.insertSubview(shade, belowSubview: view)
      view.layer.shadowColor = UIColor.black.cgColor
      view.layer.shadowOpacity = 0.18
      view.layer.shadowRadius = 12
    case .changed:
      isArmed = PastHistorySwipeRules.isArmed(distance: distance, wasArmed: isArmed)
      view.transform = CGAffineTransform(translationX: distance, y: 0)
      shade.alpha = CGFloat(PastHistorySwipeRules.shade * (1 - PastHistorySwipeRules.progress(distance: distance, width: width)))
    case .ended, .cancelled, .failed:
      let velocity = Double(recognizer.velocity(in: container).x)
      let commits = recognizer.state == .ended && PastHistorySwipeRules.commits(distance: distance, velocity: velocity, wasArmed: isArmed)
      settle(commits: commits, width: CGFloat(width), velocity: velocity, distance: distance)
    default:
      break
    }
  }

  private func settle(commits: Bool, width: CGFloat, velocity: Double, distance: Double) {
    guard let view else { return }
    let remaining = max(Double(commits ? width : 0) - distance, 1)
    let initial = min(abs(velocity) / remaining, 6)
    let spring = UISpringTimingParameters(dampingRatio: 1, initialVelocity: CGVector(dx: initial, dy: 0))
    let animator = UIViewPropertyAnimator(duration: 0.22, timingParameters: spring)
    animator.addAnimations { [weak self] in
      view.transform = commits ? CGAffineTransform(translationX: width, y: 0) : .identity
      self?.shade.alpha = 0
    }
    animator.addCompletion { [weak self, weak view] _ in
      self?.shade.removeFromSuperview()
      view?.layer.shadowOpacity = 0
      if commits {
        self?.tab?.closeFromSwipe()
      }
      view?.transform = .identity
    }
    animator.startAnimation()
  }
}
#endif
