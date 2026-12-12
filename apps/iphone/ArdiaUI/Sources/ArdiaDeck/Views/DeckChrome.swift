#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct DeckChrome: View {
  let deck: DeckModel
  let geometry: DeckGeometry
  let onIncognito: () -> Void
  let onNewTab: (Bool) -> Void

  @Environment(\.colorScheme) private var scheme
  @State private var dotsShown = false

  var body: some View {
    let side = geometry.insets.sideInset(safeSide: geometry.safeSide)
    GeometryReader { proxy in
      let keyboard = max(proxy.safeAreaInsets.bottom, 0)
      VStack(spacing: 0) {
        DeckHeaderRow(deck: deck, onIncognito: onIncognito)
          .frame(height: HitTarget.minimum)
          .padding(.top, geometry.safeTop + 26 - HitTarget.minimum / 2)
        Spacer(minLength: 0)
        if deck.snapshot.spaces.count > 1, deck.side == .normal {
          DeckSpaceDots(spaces: deck.snapshot.spaces, current: deck.aimedSpaceIndex ?? deck.snapshot.currentSpaceIndex, dark: scheme == .dark)
            .opacity(dotsShown ? 1 : 0)
            .padding(.bottom, 40 - 24 - 6)
        }
        DeckBottomBar(deck: deck, gap: geometry.insets.gap, onIncognito: onIncognito, onNewTab: onNewTab)
          .padding(.bottom, keyboard > 0 ? keyboard + geometry.insets.gap : geometry.insets.edge)
      }
      .padding(.horizontal, side)
      .frame(width: proxy.size.width, height: proxy.size.height + proxy.safeAreaInsets.bottom, alignment: .top)
    }
    .ignoresSafeArea(.container)
    .onChange(of: deck.isSpacePaging) { _, paging in
      if paging {
        withAnimation(.easeIn(duration: 0.12)) { dotsShown = true }
      } else {
        withAnimation(.easeOut(duration: 0.22).delay(0.7)) { dotsShown = false }
      }
    }
  }
}
#endif
