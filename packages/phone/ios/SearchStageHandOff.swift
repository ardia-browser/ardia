import ArdiaDesign
import UIKit

struct StageHandOff {
  var center: CGFloat?
  weak var source: UIView?
  var drop: CGFloat?
  var waiting: Task<Void, Never>?
}

extension SearchStageView {
  private static let handOffKeyboardWait: Duration = .milliseconds(600)

  func handOff(fromNativeId id: String?) {
    guard let id, let window, let view = Self.find(nativeId: id, in: window), view.window != nil, !view.bounds.isEmpty else {
      handOff.center = nil
      handOff.source = nil
      return
    }
    handOff.center = view.convert(view.bounds, to: nil).midY
    handOff.source = view
  }

  private func hideSheet(holding view: UIView?) {
    var responder = view?.next
    while let current = responder, (current as? UIViewController)?.presentingViewController == nil { responder = current.next }
    guard let sheet = (responder as? UIViewController)?.presentationController?.containerView else { return }
    sheet.alpha = 0
    sheet.isUserInteractionEnabled = false
  }

  func beginHandOff() -> Bool {
    guard let center = handOff.center, !keyboardUp, !isCommandBar, !reduceMotion, let panel else { return false }
    _ = move(.immediate) { self.hasLanded = true }
    let fieldMiddle = panel.convert(panel.bounds, to: nil).minY + fieldCenter
    _ = move(.immediate) { self.handOff.drop = center - fieldMiddle }
    hideSheet(holding: handOff.source)
    handOff.waiting?.cancel()
    handOff.waiting = Task { [weak self] in
      try? await Task.sleep(for: Self.handOffKeyboardWait)
      guard let self, !Task.isCancelled, self.handOff.drop != nil, !self.keyboardUp, self.isShown else { return }
      _ = self.move(.spring(Motion.smoothSpring, velocity: 0)) { self.handOff.drop = nil }
    }
    return true
  }
}
