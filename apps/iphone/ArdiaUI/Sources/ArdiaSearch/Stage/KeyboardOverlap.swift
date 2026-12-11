import SwiftUI
#if canImport(UIKit)
import UIKit
#endif

nonisolated enum KeyboardCurve {
  static func animation(duration: Double) -> Animation? {
    duration > 0 ? .spring(duration: duration, bounce: 0) : nil
  }

  static func overlap(keyboardTop: CGFloat, screenHeight: CGFloat) -> CGFloat {
    max(screenHeight - keyboardTop, 0)
  }
}

@MainActor
enum KeyboardMemory {
  private static let key = "search.keyboardOverlap"
  static var duration = 0.25

  static var overlap: CGFloat? {
    get {
      let stored = UserDefaults.standard.double(forKey: key)
      return stored > 0 ? stored : nil
    }
    set {
      guard let newValue, newValue != overlap else { return }
      UserDefaults.standard.set(Double(newValue), forKey: key)
    }
  }
}

extension View {
  func onKeyboardOverlapChange(_ action: @escaping (CGFloat, Double) -> Void) -> some View {
    #if canImport(UIKit)
    onReceive(NotificationCenter.default.publisher(for: UIResponder.keyboardWillChangeFrameNotification)) { note in
      guard let end = note.userInfo?[UIResponder.keyboardFrameEndUserInfoKey] as? CGRect else { return }
      let screen = (note.object as? UIScreen)?.bounds.height ?? end.maxY
      let duration = note.userInfo?[UIResponder.keyboardAnimationDurationUserInfoKey] as? Double ?? 0
      action(KeyboardCurve.overlap(keyboardTop: end.minY, screenHeight: screen), duration)
    }
    #else
    self
    #endif
  }
}
