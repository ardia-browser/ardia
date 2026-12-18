import ArdiaDesign
import ArdiaShell
import SwiftUI

nonisolated enum PinMetrics {
  static let face: CGFloat = HitTarget.minimum
  static let corner: CGFloat = Radius.control
  static let column: CGFloat = face + 2 * Spacing.small
  static let spacing: CGFloat = Spacing.page
  static let side: CGFloat = SearchGeometry.fieldGap + SearchGeometry.fieldLeading - (column - face) / 2
  static let phoneColumns = 4

  static func columns(width: CGFloat, limit: Int = .max) -> Int {
    min(max(Int(((width - 2 * side + spacing) / column).rounded(.down)), 1), max(limit, 1))
  }

  static func slot(width: CGFloat, limit: Int = .max) -> CGFloat {
    let count = CGFloat(columns(width: width, limit: limit))
    return max(min(column, (width - 2 * side - spacing * (count - 1)) / count), face)
  }

  static func gap(width: CGFloat, limit: Int = .max) -> CGFloat {
    let count = CGFloat(columns(width: width, limit: limit))
    guard count > 1 else { return 0 }
    return max((width - 2 * side - slot(width: width, limit: limit) * count) / (count - 1), 0)
  }
}

struct SearchPinsRow: View {
  let pins: [OmniboxPin]
  let width: CGFloat
  let columnLimit: Int
  let showsTitles: Bool
  let menusLive: Bool
  let open: (PinnedLink) -> Void
  let copyLink: (String) -> Void
  let share: (String) -> Void

  var body: some View {
    let shown = Array(pins.prefix(PinMetrics.columns(width: width, limit: columnLimit)))
    HStack(spacing: PinMetrics.gap(width: width, limit: columnLimit)) {
      ForEach(shown) { pin in
        tile(pin)
          .frame(width: PinMetrics.slot(width: width, limit: columnLimit))
      }
    }
    .frame(maxWidth: .infinity, alignment: .leading)
    .padding(.horizontal, PinMetrics.side)
    .padding(.top, Spacing.hairline)
    .padding(.bottom, Spacing.tight)
  }

  @ViewBuilder
  private func tile(_ pin: OmniboxPin) -> some View {
    switch pin.kind {
    case .link(let url):
      Button { open(PinnedLink(key: pin.id, url: url)) } label: { face(pin) }
        .buttonStyle(.ardiaFilled)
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
    VStack(spacing: Spacing.hairline) {
      Group {
        switch pin.kind {
        case .link(let url):
          Favicon(image: nil, pageURL: url, size: PinMetrics.face)
        case .folder:
          RoundedRectangle(cornerRadius: PinMetrics.corner, style: .continuous)
            .fill(.fill)
            .overlay {
              Image(systemName: "folder.fill")
                .font(.system(size: 22))
                .foregroundStyle(.secondary)
            }
        }
      }
      .frame(width: PinMetrics.face, height: PinMetrics.face)
      .clipShape(.rect(cornerRadius: PinMetrics.corner, style: .continuous))
      if showsTitles {
        Text(pin.title)
          .font(.caption.weight(.medium))
          .foregroundStyle(.secondary)
          .lineLimit(1)
      }
    }
  }
}
