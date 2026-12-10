import ArdiaDesign
import SwiftUI

nonisolated enum BackdropTiming {
  static let duration = 0.3
}

struct SearchBackdrop: View {
  let shown: Bool
  let incognito: Bool
  let reduceMotion: Bool

  var body: some View {
    Rectangle()
      .fill(.thickMaterial)
      .opacity(shown ? 1 : 0)
      .animation(reduceMotion ? Motion.fade : .easeOut(duration: BackdropTiming.duration), value: shown)
      .incognitoGlassScheme(incognito)
      .allowsHitTesting(false)
  }
}
