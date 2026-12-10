#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct DeckGridTile: View {
  let tab: DeckTab
  let layout: DeckGridLayout
  let isSelected: Bool
  let isHidden: Bool
  let thumbnails: TabThumbnails
  let snapshot: DeckSnapshot
  let onOpen: (CGRect) -> Void
  let onClose: () -> Void
  let onMove: (DeckSpace) -> Void

  @Environment(AppModel.self) private var app
  @Environment(\.colorScheme) private var scheme
  @Environment(\.displayScale) private var displayScale
  @Environment(\.accessibilityReduceMotion) private var reduceMotion
  @State private var swipe: CGFloat = 0
  @State private var closing = false
  @State private var faceFrame: CGRect = .zero

  var body: some View {
    let shape = RoundedRectangle(cornerRadius: layout.corner, style: .continuous)
    let accent = RGBA(SpaceInk.accent(for: app.spaceLook, dark: scheme == .dark).glyph).color
    VStack(alignment: .leading, spacing: DeckGridLayout.belowHeader) {
      HStack(spacing: DeckHeaderLayout.iconSpacing) {
        Favicon(image: nil, pageURL: tab.url, size: DeckHeaderLayout.icon)
        Text(tab.isPrivate ? DeckCopy.incognito : tab.displayTitle)
          .font(.footnote.weight(.medium))
          .lineLimit(1)
      }
      .frame(height: DeckGridLayout.headerRow, alignment: .bottom)
      .padding(.horizontal, Spacing.hairline)
      DeckCardFace(tab: tab, thumbnails: thumbnails, pixelWidth: Int(layout.columnWidth * displayScale))
        .frame(width: layout.columnWidth, height: layout.faceHeight)
        .clipShape(shape)
        .overlay(
          shape.strokeBorder(isSelected ? AnyShapeStyle(accent) : AnyShapeStyle(Color.primary.opacity(0.08)), lineWidth: isSelected ? DeckGridLayout.selectedEdge : 0.5)
        )
        .overlay(alignment: .topTrailing) {
          Button(action: closeTapped) {
            Image(systemName: "xmark")
              .font(.system(size: DeckGridLayout.closeGlyph, weight: .medium))
              .foregroundStyle(.secondary)
              .frame(width: DeckGridLayout.closePlate, height: DeckGridLayout.closePlate)
              .glassEffect(.regular.interactive(), in: .circle)
              .frame(width: HitTarget.minimum, height: HitTarget.minimum)
              .contentShape(.rect)
          }
          .buttonStyle(.plain)
          .offset(x: -(layout.closeCenterInset - HitTarget.minimum / 2), y: layout.closeCenterInset - HitTarget.minimum / 2)
          .accessibilityLabel("Close Tab")
        }
        .contentShape(.contextMenuPreview, shape)
        .contextMenu {
          DeckCardMenu(tab: tab, snapshot: snapshot, onCopy: copy, onPin: {}, onMove: onMove, onClose: onClose)
        }
        .shadow(color: .black.opacity(0.12), radius: 14, x: 0, y: 4)
        .onGeometryChange(for: CGRect.self) { proxy in proxy.frame(in: .global) } action: { faceFrame = $0 }
        .onTapGesture { onOpen(faceFrame) }
    }
    .offset(x: swipe)
    .opacity((isHidden ? 0 : 1) * DeckGridLayout.swipeOpacity(dx: swipe, width: layout.columnWidth) * (closing ? 0 : 1))
    .scaleEffect(closing ? 0.94 : 1)
    .gesture(DeckPanGesture(rule: .horizontal(activation: DeckGridLayout.swipeActivation)) { event in handleSwipe(event) })
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(tab.displayTitle)
    .accessibilityValue(tab.host)
    .accessibilityHint("Opens the tab.")
    .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
    .accessibilityAction { onOpen(faceFrame) }
    .accessibilityAction(named: "Close Tab", onClose)
  }

  private func copy() {
    DeckPasteboard.copy(tab.url, isPrivate: tab.isPrivate)
    app.toasts.show(.copiedLink())
  }

  private func closeTapped() {
    withAnimation(reduceMotion ? Motion.reducedFade : .easeOut(duration: 0.15)) {
      closing = true
    } completion: {
      onClose()
    }
  }

  private func handleSwipe(_ event: DeckPanEvent) {
    switch event.phase {
    case .began, .changed:
      swipe = event.translation.width
    case .ended:
      let dx = event.translation.width
      if DeckGridLayout.swipeCloses(dx: dx, velocity: event.velocity.width, width: layout.columnWidth) {
        app.haptics.play(.land)
        withAnimation(.interpolatingSpring(Spring(response: 0.3, dampingRatio: 1), initialVelocity: 0)) {
          swipe = DeckGridLayout.swipeFlyDistance(dx: dx, width: layout.columnWidth)
        } completion: {
          onClose()
        }
      } else {
        withAnimation(Motion.gridReflow.animation) { swipe = 0 }
      }
    case .cancelled:
      withAnimation(Motion.gridReflow.animation) { swipe = 0 }
    }
  }
}
#endif
