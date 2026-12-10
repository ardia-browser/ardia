#if canImport(UIKit)
import ArdiaDesign
import Observation
import SwiftUI
import UIKit

@Observable
public final class TabSnapshotStore: TabSnapshotProviding {
  public nonisolated static let pointWidth: CGFloat = 440
  public nonisolated static let longestFile = 3 * 1024 * 1024
  public static let memoryLimit = 24

  public private(set) var revision = 0
  @ObservationIgnored private var images: [String: UIImage] = [:]
  @ObservationIgnored private var order: [String] = []
  @ObservationIgnored private var privateIDs: Set<String> = []
  @ObservationIgnored public nonisolated let directory: URL?

  public init(directory: URL? = TabSnapshotStore.standardDirectory()) {
    self.directory = directory
  }

  public nonisolated static func standardDirectory() -> URL? {
    FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask).first?.appending(path: "TabSnapshots", directoryHint: .isDirectory)
  }

  public func snapshot(for tabID: String) -> Image? {
    image(for: tabID).map { Image(uiImage: $0) }
  }

  public func image(for tabID: String) -> UIImage? {
    if let image = images[tabID] {
      touch(tabID)
      return image
    }
    guard !privateIDs.contains(tabID), let file = file(for: tabID),
      let size = try? file.resourceValues(forKeys: [.fileSizeKey]).fileSize, size > 0, size <= Self.longestFile,
      let data = try? Data(contentsOf: file), let image = UIImage(data: data)
    else { return nil }
    remember(image, for: tabID)
    return image
  }

  public func store(_ image: UIImage, for tabID: String, isPrivate: Bool) {
    remember(image, for: tabID)
    if isPrivate {
      privateIDs.insert(tabID)
    } else if let file = file(for: tabID), let directory {
      Task { await Self.write(image, to: file, in: directory) }
    }
    revision &+= 1
  }

  public func remove(_ tabID: String) {
    images[tabID] = nil
    order.removeAll { $0 == tabID }
    privateIDs.remove(tabID)
    if let file = file(for: tabID) { try? FileManager.default.removeItem(at: file) }
    revision &+= 1
  }

  public func forgetPrivate() {
    for id in privateIDs {
      images[id] = nil
      order.removeAll { $0 == id }
    }
    privateIDs.removeAll()
    revision &+= 1
  }

  public func trimMemory(keeping live: Set<String>) {
    for id in order where !live.contains(id) && !privateIDs.contains(id) {
      images[id] = nil
    }
    order.removeAll { images[$0] == nil }
  }

  private func remember(_ image: UIImage, for tabID: String) {
    images[tabID] = image
    touch(tabID)
    while order.count > Self.memoryLimit, let oldest = order.first(where: { !privateIDs.contains($0) }) {
      images[oldest] = nil
      order.removeAll { $0 == oldest }
    }
  }

  private func touch(_ tabID: String) {
    order.removeAll { $0 == tabID }
    order.append(tabID)
  }

  private func file(for tabID: String) -> URL? {
    Self.file(for: tabID, in: directory)
  }

  public nonisolated static func file(for tabID: String, in directory: URL?) -> URL? {
    guard let directory, let name = TabFileName.make(tabID, extension: "jpg") else { return nil }
    return directory.appending(path: name)
  }

  @concurrent
  private nonisolated static func write(_ image: UIImage, to file: URL, in directory: URL) async {
    guard let data = image.jpegData(compressionQuality: 0.72), data.count <= longestFile else { return }
    try? FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    try? data.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
  }
}
#endif
