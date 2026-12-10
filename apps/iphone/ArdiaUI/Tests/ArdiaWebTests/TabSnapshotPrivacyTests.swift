#if canImport(UIKit)
import Foundation
import Testing
import UIKit
@testable import ArdiaWeb

@Suite struct TabSnapshotPrivacyTests {
  func image() -> UIImage {
    UIGraphicsImageRenderer(size: CGSize(width: 4, height: 4)).image { context in
      UIColor.red.setFill()
      context.fill(CGRect(x: 0, y: 0, width: 4, height: 4))
    }
  }

  @Test func `an Incognito snapshot never reaches the disk`() async throws {
    let directory = FileManager.default.temporaryDirectory.appending(path: "snapshots-\(UUID().uuidString)", directoryHint: .isDirectory)
    defer { try? FileManager.default.removeItem(at: directory) }
    let store = TabSnapshotStore(directory: directory)
    store.store(image(), for: "private-tab", isPrivate: true)
    store.store(image(), for: "normal-tab", isPrivate: false)
    #expect(store.image(for: "private-tab") != nil)
    for _ in 0..<200 where !FileManager.default.fileExists(atPath: directory.appending(path: "normal-tab.jpg").path(percentEncoded: false)) {
      try await Task.sleep(for: .milliseconds(10))
    }
    let files = (try? FileManager.default.contentsOfDirectory(atPath: directory.path(percentEncoded: false))) ?? []
    #expect(files == ["normal-tab.jpg"])
    let located = try #require(TabSnapshotStore.file(for: "normal-tab", in: store.directory))
    #expect(FileManager.default.fileExists(atPath: located.path(percentEncoded: false)))
    #expect(TabSnapshotStore.file(for: "private-tab", in: store.directory).map { FileManager.default.fileExists(atPath: $0.path(percentEncoded: false)) } == false)
    store.forgetPrivate()
    #expect(store.image(for: "private-tab") == nil)
  }
}
#endif
