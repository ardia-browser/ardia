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

  #if os(iOS)
  @MainActor public static func offer(_ file: URL) {
    guard let size = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize, size <= largestFile,
      let data = try? Data(contentsOf: file),
      let pass = try? PKPass(data: data),
      let sheet = PKAddPassesViewController(pass: pass)
    else { return }
    present(sheet)
  }

  @MainActor private static func present(_ sheet: UIViewController) {
    let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first { $0.activationState == .foregroundActive }
    guard var top = scene?.keyWindow?.rootViewController else { return }
    while let next = top.presentedViewController {
      if next.isBeingDismissed, let leaving = next.transitionCoordinator {
        leaving.animate(alongsideTransition: nil) { _ in present(sheet) }
        return
      }
      top = next
    }
    top.present(sheet, animated: true)
  }
  #endif
}
