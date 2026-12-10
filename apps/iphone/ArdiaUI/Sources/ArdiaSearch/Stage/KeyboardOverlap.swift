import SwiftUI
#if canImport(UIKit)
import UIKit
#endif

nonisolated enum KeyboardCurve {
  static let animation = Animation.interpolatingSpring(mass: 3, stiffness: 1000, damping: 500)

  static func overlap(keyboardTop: CGFloat, screenHeight: CGFloat) -> CGFloat {
    max(screenHeight - keyboardTop, 0)
  }
}

extension View {
  func onKeyboardOverlapChange(_ action: @escaping (CGFloat, Bool) -> Void) -> some View {
    #if canImport(UIKit)
    onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification)) { note in
      guard let end = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
      let screen = (note.object as? UIScreen)?.bounds.height ?? end.maxY
      let duration = note.userInfo?[UIResponder.keyboardAnimationDurationUserInfoKey] as? Double ?? 0
      action(KeyboardCurve.overlap(keyboardTop: end.minY, screenHeight: screen), duration > 0)
    }
    #else
    self
    #endif
  }
}
