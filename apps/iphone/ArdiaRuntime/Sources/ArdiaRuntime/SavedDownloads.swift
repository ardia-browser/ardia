import ArdiaCoreKit
import Foundation

nonisolated struct SavedDownloads {
  private let names: Set<String>
  private let namesByCleanName: [String: [String]]
  private let directory: URL?

  init(directory: URL?) {
    let found = directory.flatMap { try? FileManager.default.contentsOfDirectory(atPath: $0.path(percentEncoded: false)) } ?? []
    self.directory = directory
    names = Set(found)
    namesByCleanName = Dictionary(grouping: found) { cleanFileName(name: $0) }
  }

  func file(named name: String) -> URL? {
    if names.contains(name) { return directory?.appending(path: name) }
    guard let alike = namesByCleanName[name], alike.count == 1 else { return nil }
    return directory?.appending(path: alike[0])
  }
}
