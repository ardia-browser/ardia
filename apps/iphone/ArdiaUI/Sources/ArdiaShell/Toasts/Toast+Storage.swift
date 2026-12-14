import ArdiaDesign
import Foundation

extension Toast {
  public static func storageProblem(_ code: StorageCode) -> Toast {
    switch code {
    case .newerSchema:
      Toast(key: "storage-newer", title: "Update Ardia to See Your Tabs", tone: .warning, length: .long, outcome: .warning)
    case .protectedDataUnavailable:
      Toast(key: "storage-locked", title: "Unlock iPhone to Load Tabs", systemImage: "lock.fill", length: .long)
    case .corrupt:
      Toast(key: "storage-corrupt", title: "Couldn’t Load Saved Tabs", tone: .warning, length: .long, outcome: .warning)
    case .busy, .full, .io:
      .unsavedChanges()
    }
  }
}
