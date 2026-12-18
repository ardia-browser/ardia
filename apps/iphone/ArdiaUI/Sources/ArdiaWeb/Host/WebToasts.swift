import ArdiaDesign
import ArdiaShell
import Foundation

extension Toast {
  static func translationFailed() -> Toast {
    Toast(key: "translation-failed", title: String(localized: "Couldn’t Translate This Page"), systemImage: "translate", outcome: .warning)
  }

  static func noAppCanOpen() -> Toast {
    Toast(key: "no-app", title: String(localized: "No App Can Open This Link"), systemImage: "hand.raised", outcome: .warning)
  }
}
