#if os(iOS)
import ArdiaDesign
import SwiftUI

struct DeckBackdrop: View {
  let look: SpaceLook
  let incognito: Bool

  @Environment(\.colorScheme) private var scheme
  @Environment(\.accessibilityReduceTransparency) private var reduceTransparency

  var body: some View {
    SpaceGradient(look: look, incognito: incognito, dark: scheme == .dark)
      .ignoresSafeArea()
      .accessibilityHidden(true)
  }
}
#endif
