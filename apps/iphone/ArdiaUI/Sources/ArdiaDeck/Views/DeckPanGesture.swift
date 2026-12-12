#if os(iOS)
import SwiftUI
import UIKit

struct DeckPanGesture: UIGestureRecognizerRepresentable {
  var rule: DeckPanRule = .any
  var isEnabled = true
  var shouldBegin: (CGPoint) -> Bool = { _ in true }
  var onEvent: (DeckPanEvent) -> Void

  final class Coordinator: NSObject, UIGestureRecognizerDelegate {
    var rule: DeckPanRule = .any
    var shouldBegin: (CGPoint) -> Bool = { _ in true }
    var start: CGPoint = .zero

    func gestureRecognizerShouldBegin(_ gestureRecognizer: UIGestureRecognizer) -> Bool {
      guard let pan = gestureRecognizer as? UIPanGestureRecognizer, let view = pan.view else { return false }
      let translation = pan.translation(in: view)
      let location = pan.location(in: view)
      let origin = CGPoint(x: location.x - translation.x, y: location.y - translation.y)
      if case .horizontal = rule {
        let velocity = pan.velocity(in: view)
        guard abs(velocity.x) > abs(velocity.y) else { return false }
      }
      return shouldBegin(origin)
    }

    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
      false
    }
  }

  func makeCoordinator(converter: CoordinateSpaceConverter) -> Coordinator {
    Coordinator()
  }

  func makeUIGestureRecognizer(context: Context) -> UIPanGestureRecognizer {
    let pan = UIPanGestureRecognizer()
    pan.maximumNumberOfTouches = 1
    pan.delegate = context.coordinator
    return pan
  }

  func updateUIGestureRecognizer(_ recognizer: UIPanGestureRecognizer, context: Context) {
    context.coordinator.rule = rule
    context.coordinator.shouldBegin = shouldBegin
    recognizer.isEnabled = isEnabled
  }

  func handleUIGestureRecognizerAction(_ recognizer: UIPanGestureRecognizer, context: Context) {
    let location = context.converter.localLocation
    let translation = context.converter.localTranslation ?? .zero
    let velocity = context.converter.localVelocity ?? .zero
    let phase: DeckPanPhase
    switch recognizer.state {
    case .began:
      context.coordinator.start = CGPoint(x: location.x - translation.x, y: location.y - translation.y)
      phase = .began
    case .changed:
      phase = .changed
    case .ended:
      phase = .ended
    case .cancelled, .failed:
      phase = .cancelled
    default:
      return
    }
    onEvent(DeckPanEvent(
      phase: phase,
      start: context.coordinator.start,
      translation: CGSize(width: translation.x, height: translation.y),
      velocity: CGSize(width: velocity.x, height: velocity.y)
    ))
  }
}
#endif
