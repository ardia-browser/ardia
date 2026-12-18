import Foundation

nonisolated struct PageCoverCaption: Equatable {
  let title: String
  let host: String

  init(stored: String?, coreTitle: String, pageTitle: String, host: String) {
    self.host = host
    let candidates = [stored ?? "", coreTitle, pageTitle]
    title = candidates.first { !$0.isEmpty } ?? host
  }
}
