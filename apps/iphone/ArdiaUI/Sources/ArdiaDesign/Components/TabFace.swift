import SwiftUI

public struct TabFace: View {
  nonisolated public static let cardWidthRatio: CGFloat = 0.655
  public static let fill = ColorRoles.cardSurface.color

  let title: String
  let host: String
  let pageURL: String

  public init(title: String, host: String, pageURL: String) {
    self.title = title
    self.host = host
    self.pageURL = pageURL
  }

  public var body: some View {
    VStack(alignment: .leading, spacing: Spacing.small) {
      Favicon(image: nil, pageURL: pageURL, size: 32)
      Text(title)
        .font(.body.weight(.semibold))
        .foregroundStyle(.primary)
        .lineLimit(4)
      if !host.isEmpty, host != title {
        Text(host)
          .font(.subheadline)
          .foregroundStyle(.secondary)
          .lineLimit(1)
      }
    }
    .padding(.horizontal, Spacing.page)
    .padding(.top, 48)
    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
    .background(Self.fill)
  }
}
