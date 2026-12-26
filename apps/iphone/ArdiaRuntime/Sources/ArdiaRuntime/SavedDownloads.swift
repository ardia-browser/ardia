import ArdiaCoreKit
import Foundation

nonisolated struct SavedDownloads {
  private let names: Set<String>
  private let namesByCleanName: [String: String]
  private let directory: URL?

  init(directory: URL?) {
    let found = directory.flatMap { try? FileManager.default.contentsOfDirectory(atPath: $0.path(percentEncoded: false)) } ?? []
    self.directory = directory
    names = Set(found)
    namesByCleanName = Dictionary(found.sorted().map { (cleanFileName(name: $0), $0) }, uniquingKeysWith: { first, _ in first })
  }

  func file(named name: String) -> URL? {
    guard let saved = names.contains(name) ? name : namesByCleanName[name] else { return nil }
    return directory?.appending(path: saved)
  }
}
