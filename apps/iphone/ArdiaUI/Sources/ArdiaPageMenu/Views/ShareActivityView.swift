#if os(iOS)
import SwiftUI
import UIKit

struct ShareActivityView: UIViewControllerRepresentable {
  let url: String

  func makeUIViewController(context: Context) -> UIActivityViewController {
    let items: [Any] = URL(string: url).map { [$0] } ?? []
    return UIActivityViewController(activityItems: items, applicationActivities: nil)
  }

  func updateUIViewController(_ controller: UIActivityViewController, context: Context) {}
}
#endif
