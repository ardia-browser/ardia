#if os(iOS)
import ArdiaDesign
import ArdiaShell
import SwiftUI

struct DeckCardPlacement: Hashable {
  let frame: CGRect
  let scale: CGFloat
  let header: DeckHeaderLayout
  let headerOpacity: CGFloat
  let zIndex: Double
}

struct DeckCardView: View {
  let tab: DeckTab
  let placement: DeckCardPlacement
  let size: CGSize
  let corner: CGFloat
  let isSelected: Bool
  let isHidden: Bool
  let thumbnails: TabThumbnails
  let snapshot: DeckSnapshot
  let onClose: () -> Void
  let onCopy: () -> Void
  let onPin: () -> Void
  let onMove: (DeckSpace) -> Void

  @Environment(\.displayScale) private var displayScale

  var body: some View {
    let shape = RoundedRectangle(cornerRadius: corner, style: .continuous)
    ZStack(alignment: .topLeading) {
      DeckCardHeader(tab: tab, layout: placement.header, onClose: onClose)
        .offset(
          x: placement.header.left - (placement.frame.midX - size.width / 2),
          y: placement.frame.minY - (placement.frame.midY - size.height / 2) - DeckGeometry.headerGap - DeckHeaderLayout.height
        )
        .opacity(placement.headerOpacity)
      DeckCardFace(tab: tab, thumbnails: thumbnails, pixelWidth: Int(size.width * displayScale))
        .frame(width: size.width, height: size.height)
        .clipShape(shape)
        .overlay(shape.strokeBorder(Color.primary.opacity(0.08), lineWidth: 0.5))
        .overlay(alignment: .topLeading) {
          if let device = tab.receivedFrom {
            ReceivedBadge(device: device)
          }
        }
        .contentShape(.contextMenuPreview, shape)
        .contextMenu {
          DeckCardMenu(tab: tab, snapshot: snapshot, onCopy: onCopy, onPin: onPin, onMove: onMove, onClose: onClose)
        } preview: {
          DeckCardFace(tab: tab, thumbnails: thumbnails, pixelWidth: Int(size.width * displayScale))
            .frame(width: size.width, height: size.height)
            .clipShape(shape)
        }
        .scaleEffect(placement.scale, anchor: .center)
        .shadow(color: .black.opacity(0.16), radius: 18, x: -2, y: 4)
    }
    .frame(width: size.width, height: size.height, alignment: .topLeading)
    .position(x: placement.frame.midX, y: placement.frame.midY)
    .opacity(isHidden ? 0 : 1)
    .zIndex(placement.zIndex)
    .accessibilityElement(children: .ignore)
    .accessibilityLabel(tab.displayTitle)
    .accessibilityValue(tab.isPrivate ? "Incognito, " + tab.host : tab.host)
    .accessibilityHint("Opens the tab.")
    .accessibilityAddTraits(isSelected ? [.isButton, .isSelected] : .isButton)
    .accessibilityAction(named: "Close Tab", onClose)
  }
}

struct ReceivedBadge: View {
  let device: String

  @Environment(\.colorScheme) private var scheme
  @Environment(AppModel.self) private var app

  var body: some View {
    Label("From Your Mac", systemImage: "laptopcomputer")
      .font(.caption2.weight(.semibold))
      .labelStyle(.titleAndIcon)
      .padding(.horizontal, 8)
      .padding(.vertical, 4)
      .foregroundStyle(RGBA(SpaceInk.accent(for: app.spaceLook, dark: scheme == .dark).onFill).color)
      .background(RGBA(SpaceInk.accent(for: app.spaceLook, dark: scheme == .dark).fill).color, in: .capsule)
      .padding(10)
      .accessibilityLabel("From \(device)")
  }
}
#endif
