#if canImport(UIKit)
import ArdiaDesign
import SwiftUI

enum OverlayMotion {
  static let bannerLift: CGFloat = -18
  static let pillDrop: CGFloat = 12
  static let pillScale: CGFloat = 0.96

  static func banner(reduceMotion: Bool) -> AnyTransition {
    if reduceMotion { return .opacity.animation(Motion.fade) }
    return .asymmetric(
      insertion: .opacity.combined(with: .offset(y: bannerLift)).animation(Motion.layout.animation),
      removal: .opacity.combined(with: .offset(y: bannerLift)).animation(Motion.depart.animation)
    )
  }

  static func pill(reduceMotion: Bool) -> AnyTransition {
    if reduceMotion { return .opacity.animation(Motion.fade) }
    let travel = AnyTransition.opacity
      .combined(with: .offset(y: pillDrop))
      .combined(with: .scale(scale: pillScale, anchor: .bottom))
    return .asymmetric(
      insertion: travel.animation(Motion.layout.animation),
      removal: travel.animation(Motion.fade)
    )
  }
}
#endif
