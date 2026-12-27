#if os(iOS)
import SwiftUI
import UIKit

struct WindowControlsClearance: UIViewRepresentable {
  func makeUIView(context: Context) -> WindowControlsClearanceView { WindowControlsClearanceView() }

  func updateUIView(_ view: WindowControlsClearanceView, context: Context) {}
}

final class WindowControlsClearanceView: UIView {
  override func didMoveToWindow() {
    super.didMoveToWindow()
    clearWindowControls()
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    clearWindowControls()
  }

  override func safeAreaInsetsDidChange() {
    super.safeAreaInsetsDidChange()
    clearWindowControls()
  }

  private func clearWindowControls() {
    guard traitCollection.userInterfaceIdiom == .pad, let window, let root = window.rootViewController else { return }
    let extra = max(window.edgeInsets(for: .safeArea(cornerAdaptation: .vertical)).top - window.safeAreaInsets.top, 0)
    guard root.additionalSafeAreaInsets.top != extra else { return }
    root.additionalSafeAreaInsets.top = extra
  }
}
#endif
