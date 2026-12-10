import SwiftUI

nonisolated enum BackdropTiming {
  static let duration = 0.34
  static let reducedDuration = 0.2
}

#if canImport(UIKit)
import UIKit

struct SearchBackdrop: UIViewRepresentable {
  let shown: Bool
  let incognito: Bool
  let reduceMotion: Bool

  func makeCoordinator() -> Coordinator { Coordinator() }

  func makeUIView(context: Context) -> UIVisualEffectView {
    let view = UIVisualEffectView(effect: nil)
    view.isUserInteractionEnabled = false
    return view
  }

  func updateUIView(_ view: UIVisualEffectView, context: Context) {
    let coordinator = context.coordinator
    let state = Coordinator.State(shown: shown, incognito: incognito)
    guard coordinator.state != state else { return }
    let previous = coordinator.state
    coordinator.state = state
    let effect = shown ? UIBlurEffect(style: incognito ? .systemThickMaterialDark : .systemThickMaterial) : nil
    if let running = coordinator.animator, running.isRunning {
      if previous?.incognito == incognito {
        running.isReversed.toggle()
      } else if !running.isReversed {
        running.addAnimations { view.effect = effect }
      } else {
        running.stopAnimation(false)
        running.finishAnimation(at: .current)
        start(effect, on: view, coordinator: coordinator)
      }
      return
    }
    start(effect, on: view, coordinator: coordinator)
  }

  private func start(_ effect: UIVisualEffect?, on view: UIVisualEffectView, coordinator: Coordinator) {
    let animator: UIViewPropertyAnimator
    if reduceMotion {
      animator = UIViewPropertyAnimator(duration: BackdropTiming.reducedDuration, curve: .easeOut) { view.effect = effect }
    } else {
      animator = UIViewPropertyAnimator(
        duration: BackdropTiming.duration,
        controlPoint1: CGPoint(x: 0.35, y: 0),
        controlPoint2: CGPoint(x: 0.25, y: 1)
      ) { view.effect = effect }
    }
    animator.pausesOnCompletion = false
    animator.startAnimation()
    coordinator.animator = animator
  }

  static func dismantleUIView(_ view: UIVisualEffectView, coordinator: Coordinator) {
    coordinator.animator?.stopAnimation(true)
  }

  final class Coordinator {
    struct State: Equatable {
      var shown: Bool
      var incognito: Bool
    }

    var state: State?
    var animator: UIViewPropertyAnimator?
  }
}
#else
struct SearchBackdrop: View {
  let shown: Bool
  let incognito: Bool
  let reduceMotion: Bool

  var body: some View {
    Rectangle()
      .fill(.thickMaterial)
      .opacity(shown ? 1 : 0)
      .animation(.easeOut(duration: BackdropTiming.reducedDuration), value: shown)
  }
}
#endif
