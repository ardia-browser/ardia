#if os(iOS)
import Observation
import PassKit
import UIKit

final class WalletPresenter: NSObject, PKAddPassesViewControllerDelegate, UIAdaptivePresentationControllerDelegate {
  var showsPrivate: () -> Bool = { false }
  private var queue = WalletQueue()
  private var sheet: PKAddPassesViewController?
  private var isOnScreen = false
  private var isWatching = false

  func offer(_ file: URL, isPrivate: Bool) {
    queue.add(.init(file: file, isPrivate: isPrivate))
    update()
  }

  func update(isActive: Bool = UIApplication.shared.applicationState == .active) {
    if isOnScreen, sheet?.presentingViewController == nil {
      sheet = nil
      isOnScreen = false
      queue.putBack()
    }
    switch queue.next(isActive: isActive, showsPrivate: showsPrivate()) {
    case .keep:
      break
    case .hide:
      dismiss()
      Task { self.update() }
    case .show(let offer):
      guard let made = WalletPass.sheet(for: offer.file) else {
        queue.closed()
        update(isActive: isActive)
        return
      }
      made.delegate = self
      let departure = WalletDeparture()
      departure.onLeave = { [weak self, weak made] in
        Task {
          guard let self, let made, made === self.sheet else { return }
          self.update()
        }
      }
      made.view.addSubview(departure)
      sheet = made
      present(made)
    }
    watch()
  }

  func forgetPrivate() {
    guard queue.forgetPrivate() else { return }
    dismiss()
    update()
  }

  func addPassesViewControllerDidFinish(_ controller: PKAddPassesViewController) {
    guard controller === sheet else { return }
    forgetSheet()
    controller.dismiss(animated: true) { [weak self] in self?.update() }
  }

  func presentationControllerDidDismiss(_ presentationController: UIPresentationController) {
    guard presentationController.presentedViewController === sheet else { return }
    forgetSheet()
    update()
  }

  private func forgetSheet() {
    sheet = nil
    isOnScreen = false
    queue.closed()
  }

  private func dismiss() {
    sheet?.presentingViewController?.dismiss(animated: false)
    sheet = nil
    isOnScreen = false
  }

  private func giveBack() {
    sheet = nil
    isOnScreen = false
    queue.putBack()
    watch()
  }

  private func present(_ made: PKAddPassesViewController) {
    guard made === sheet, let offer = queue.current else { return }
    let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first { $0.activationState == .foregroundActive }
    guard !offer.isPrivate || showsPrivate(), var top = scene?.keyWindow?.rootViewController else { return giveBack() }
    while let next = top.presentedViewController {
      if next.isBeingDismissed, let leaving = next.transitionCoordinator {
        let queued = leaving.animate(alongsideTransition: nil) { [weak self] _ in self?.present(made) }
        if !queued { giveBack() }
        return
      }
      top = next
    }
    top.present(made, animated: true)
    made.presentationController?.delegate = self
    isOnScreen = true
  }

  private func watch() {
    guard queue.holdsPrivate, !isWatching else { return }
    isWatching = true
    withObservationTracking {
      _ = showsPrivate()
    } onChange: { [weak self] in
      Task { @MainActor in
        self?.isWatching = false
        self?.update()
      }
    }
  }
}

private final class WalletDeparture: UIView {
  var onLeave: () -> Void = {}

  override func didMoveToWindow() {
    super.didMoveToWindow()
    if window == nil { onLeave() }
  }
}
#endif
