#if os(iOS)
  import SwiftUI

  struct ShareLinkRow: View {
    let link: CheckedLink
    let isSelected: Bool
    let choose: () -> Void

    var body: some View {
      Button(action: choose) {
        HStack(spacing: 12) {
          VStack(alignment: .leading, spacing: 2) {
            Text(verbatim: link.host.isEmpty ? link.url : link.host)
              .foregroundStyle(Color.primary)
            Text(verbatim: link.url)
              .font(.footnote)
              .foregroundStyle(Color.secondary)
              .lineLimit(1)
              .truncationMode(.middle)
          }
          Spacer(minLength: 8)
          Image(systemName: "checkmark")
            .font(.body.weight(.semibold))
            .foregroundStyle(.tint)
            .opacity(isSelected ? 1 : 0)
            .dynamicTypeSize(...DynamicTypeSize.xxxLarge)
            .accessibilityHidden(true)
        }
        .contentShape(.rect)
      }
      .accessibilityAddTraits(isSelected ? .isSelected : [])
    }
  }
#endif
