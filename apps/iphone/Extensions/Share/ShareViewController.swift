import ArdiaDesign
import SwiftUI
import UIKit

final class ShareViewController: UIViewController {
  override func viewDidLoad() {
    super.viewDidLoad()
    let host = UIHostingController(rootView: SharePlaceholder { [weak self] in self?.finish() })
    addChild(host)
    host.view.frame = view.bounds
    host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
    view.addSubview(host.view)
    host.didMove(toParent: self)
  }

  private func finish() {
    extensionContext?.completeRequest(returningItems: nil)
  }
}

struct SharePlaceholder: View {
  let done: () -> Void

  var body: some View {
    NavigationStack {
      ContentUnavailableView("Send to Mac", systemImage: "laptopcomputer")
        .toolbar {
          ToolbarItem(placement: .cancellationAction) {
            Button("Cancel", systemImage: "xmark", action: done)
          }
        }
    }
  }
}
