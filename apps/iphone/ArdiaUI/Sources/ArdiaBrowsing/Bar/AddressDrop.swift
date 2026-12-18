import ArdiaShell
import SwiftUI

struct AddressDrop: ViewModifier {
  let url: URL?
  let open: (UntrustedText) -> Void

  func body(content: Content) -> some View {
    dragged(content)
      .dropDestination(for: UntrustedText.self) { items, _ in
        guard let first = items.first else { return }
        open(first)
      }
      .accessibilityDropPoint(.center, description: "Open")
  }

  @ViewBuilder
  private func dragged(_ content: Content) -> some View {
    if #available(iOS 27, *) {
      content
        .draggable(URL.self, id: \.absoluteString, item: url)
        .dragConfiguration(DragConfiguration(operationsOutsideApp: .init(allowCopy: true)))
    } else if let url {
      content.draggable(url)
    } else {
      content
    }
  }
}
