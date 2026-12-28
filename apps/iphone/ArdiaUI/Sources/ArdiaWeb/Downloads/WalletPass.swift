import Foundation
#if os(iOS)
import PassKit
import UIKit
#endif

nonisolated public enum WalletPass {
  public static let largestFile = 32 * 1024 * 1024

  public static func matches(name: String, mimeType: String?) -> Bool {
    mimeType?.lowercased() == "application/vnd.apple.pkpass" || (name as NSString).pathExtension.lowercased() == "pkpass"
  }

  static func fits(_ size: Int) -> Bool {
    size <= largestFile
  }

  #if os(iOS)
  @MainActor static func sheet(for file: URL) -> UIViewController? {
    guard let size = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize, fits(size),
      let data = try? Data(contentsOf: file),
      let pass = try? PKPass(data: data)
    else { return nil }
    return PKAddPassesViewController(pass: pass)
  }

  @MainActor static func present(_ sheet: UIViewController, allowed: @escaping @MainActor () -> Bool) {
    let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first { $0.activationState == .foregroundActive }
    guard allowed(), var top = scene?.keyWindow?.rootViewController else { return }
    while let next = top.presentedViewController {
      if next.isBeingDismissed, let leaving = next.transitionCoordinator {
        leaving.animate(alongsideTransition: nil) { _ in present(sheet, allowed: allowed) }
        return
      }
      top = next
    }
    top.present(sheet, animated: true)
  }
  #endif
}

struct WalletOffers {
  struct Offer: Equatable {
    var file: URL
    var isPrivate: Bool
  }

  private var waiting: Offer?

  mutating func add(_ offer: Offer) {
    waiting = offer
  }

  mutating func take(isActive: Bool, showingPrivate: Bool) -> Offer? {
    guard isActive, let offer = waiting else { return nil }
    waiting = nil
    return !offer.isPrivate || showingPrivate ? offer : nil
  }

  mutating func forgetPrivate() {
    if waiting?.isPrivate == true { waiting = nil }
  }
}
