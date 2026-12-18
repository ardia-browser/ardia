#if os(iOS)
import ArdiaDesign
import SwiftUI

struct PageMenuTiles: View {
  let isEnabled: Bool
  let isPrivate: Bool
  @State private var order = PageMenuTile.preferredOrder()

  let run: (PageMenuTile) -> Void
  @Environment(\.dynamicTypeSize) private var dynamicTypeSize
  @ScaledMetric(relativeTo: .body) private var iconColumn: CGFloat = MenuRow.iconColumn
  @State private var width: CGFloat = 0

  var body: some View {
    let scale = Typography.fontScale(for: dynamicTypeSize)
    let columns = width > 0 ? PageMenuLayout.tileColumns(available: width, captions: PageMenuTile.allCases.map(\.title), fontScale: scale) : 4
    Group {
      if columns == 4 {
        HStack(alignment: .top, spacing: 0) {
          ForEach(order) { tile in
            TileButton(tile: tile, isEnabled: isEnabled) { tap(tile) }
          }
        }
        .padding(.vertical, Spacing.hairline)
      } else {
        VStack(spacing: 0) {
          ForEach(Array(order.enumerated()), id: \.element) { index, tile in
            if index > 0 { Divider().padding(.leading, Spacing.page + iconColumn + MenuRow.iconGap) }
            TileRow(tile: tile, isEnabled: isEnabled, iconColumn: iconColumn) { tap(tile) }
          }
        }
      }
    }
    .frame(maxWidth: .infinity)
    .background(Color(.secondarySystemGroupedBackground))
    .clipShape(.rect(cornerRadius: PageMenuLayout.groupCorner, style: .continuous))
    .onGeometryChange(for: CGFloat.self) { $0.size.width } action: { width = $0 }
  }

  private func tap(_ tile: PageMenuTile) {
    if !isPrivate { tile.recordUse() }
    run(tile)
  }
}

private struct TileButton: View {
  let tile: PageMenuTile
  let isEnabled: Bool
  let action: () -> Void

  var body: some View {
    Button(action: action) {
      VStack(spacing: Spacing.hairline) {
        Image(systemName: tile.systemImage)
          .font(.title2)
          .frame(height: 30)
          .foregroundStyle(isEnabled ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
        Text(tile.title)
          .font(.caption.weight(.medium))
          .foregroundStyle(isEnabled ? AnyShapeStyle(.secondary) : AnyShapeStyle(.tertiary))
          .multilineTextAlignment(.center)
          .lineLimit(2)
          .fixedSize(horizontal: false, vertical: true)
          .accessibilityHidden(true)
      }
      .frame(maxWidth: .infinity, minHeight: 64)
      .padding(.vertical, Spacing.tight)
      .contentShape(.rect)
    }
    .buttonStyle(.ardiaGlyphOnGlass)
    .disabled(!isEnabled)
    .accessibilityLabel(Text(tile.title))
  }
}

private struct TileRow: View {
  let tile: PageMenuTile
  let isEnabled: Bool
  let iconColumn: CGFloat
  let action: () -> Void

  var body: some View {
    Button(action: action) {
      HStack(spacing: MenuRow.iconGap) {
        Image(systemName: tile.systemImage)
          .font(.title3)
          .frame(width: iconColumn)
          .accessibilityHidden(true)
        Text(tile.title)
          .font(.body)
          .padding(.vertical, Spacing.tight)
          .frame(maxWidth: .infinity, alignment: .leading)
      }
      .foregroundStyle(isEnabled ? AnyShapeStyle(.primary) : AnyShapeStyle(.tertiary))
      .padding(.horizontal, Spacing.page)
      .frame(minHeight: 52)
      .contentShape(.rect)
    }
    .buttonStyle(.ardiaRow)
    .disabled(!isEnabled)
  }
}
#endif
