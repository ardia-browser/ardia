import ArdiaDesign
import ArdiaShell
import SwiftUI

nonisolated enum PinMetrics {
  static let height: CGFloat = HitTarget.minimum + Spacing.tight
  static let icon: CGFloat = 24
  static let narrowest: CGFloat = 64
  static let spacing: CGFloat = Spacing.tight
  static let side: CGFloat = SearchGeometry.fieldGap
  static let corner: CGFloat = SearchGeometry.keyboardCornerRadius - side
  static let rowContentTop: CGFloat = RowMetrics.verticalInset + Spacing.small / 2
  static func bottom(hasRows: Bool) -> CGFloat { hasRows ? side - rowContentTop : side }
  static let phoneColumns = 4

  static func columns(width: CGFloat, limit: Int = .max) -> Int {
    min(max(Int(((width - 2 * side + spacing) / (narrowest + spacing)).rounded(.down)), 1), max(limit, 1))
  }
}

struct SearchPinsRow: View {
  let pins: [OmniboxPin]
  let width: CGFloat
  let columnLimit: Int
  let menusLive: Bool
  let open: (PinnedLink) -> Void
  let copyLink: (String) -> Void
  let share: (String) -> Void

  var body: some View {
    HStack(spacing: PinMetrics.spacing) {
      ForEach(pins.prefix(PinMetrics.columns(width: width, limit: columnLimit))) { pin in
        tile(pin)
          .frame(maxWidth: .infinity)
      }
    }
    .padding(.horizontal, PinMetrics.side)
  }

  @ViewBuilder
  private func tile(_ pin: OmniboxPin) -> some View {
    switch pin.kind {
    case .link(let url):
      Button { open(PinnedLink(key: pin.id, url: url)) } label: { face(pin) }
        .buttonStyle(.ardiaFilled)
        .liftShape(cornerRadius: PinMetrics.corner)
        .draggableLink(url)
        .contextMenu {
          Button("Open", systemImage: "arrow.up.forward") { open(PinnedLink(key: pin.id, url: url)) }
          Button("Copy Link", systemImage: "link") { copyLink(url) }
          Button("Share", systemImage: "square.and.arrow.up") { share(url) }
        }
        .accessibilityLabel(pin.title)
    case .folder(let links):
      face(pin)
        .overlay {
          if menusLive {
            Menu {
              ForEach(links, id: \.url) { link in
                Button(link.title) { open(PinnedLink(key: PinnedLink.folderKey(pin: pin.id, url: link.url), url: link.url)) }
              }
            } label: {
              Color.clear.contentShape(.rect)
            }
            .buttonStyle(.plain)
            .accessibilityLabel(pin.title)
            .accessibilityHint("Shows the tabs in this folder.")
          }
        }
        .accessibilityElement(children: .contain)
    }
  }

  private func face(_ pin: OmniboxPin) -> some View {
    let shape = RoundedRectangle(cornerRadius: PinMetrics.corner, style: .continuous)
    return Group {
      switch pin.kind {
      case .link(let url):
        Favicon(image: nil, pageURL: url, size: PinMetrics.icon)
      case .folder:
        Image(systemName: "folder.fill")
          .font(.system(size: 18))
          .foregroundStyle(.secondary)
      }
    }
    .frame(maxWidth: .infinity, minHeight: PinMetrics.height, maxHeight: PinMetrics.height)
    .background(.fill.tertiary, in: shape)
    .contentShape(shape)
  }
}
