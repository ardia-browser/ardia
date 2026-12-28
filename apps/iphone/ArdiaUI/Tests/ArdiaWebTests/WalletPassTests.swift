#if canImport(WebKit)
import Foundation
import Testing
import WebKit
@testable import ArdiaWeb

@Suite struct WalletPassTests {
  @Test(arguments: [
    ("card.pkpass", "application/vnd.apple.pkpass", true),
    ("card.pkpass", "application/octet-stream", true),
    ("ticket", "application/vnd.apple.pkpass", true),
    ("notes.txt", "text/plain", false),
  ])
  func `a finished download is offered to Wallet only when it is a pass`(name: String, mimeType: String, isPass: Bool) async throws {
    let folder = FileManager.default.temporaryDirectory.appending(path: "ardia-pass-\(UUID().uuidString)", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    let source = folder.appending(path: name)
    try Data(count: 512).write(to: source)
    let center = DownloadCenter(directory: folder.appending(path: "Downloads", directoryHint: .isDirectory), privateRoot: nil)
    var offered: [URL] = []
    center.onPass = { file, _ in offered.append(file) }
    let download = await WKWebView().startDownload(using: URLRequest(url: source))
    center.track(download, isPrivate: false)
    download.delegate = nil
    let response = URLResponse(url: source, mimeType: mimeType, expectedContentLength: 512, textEncodingName: nil)
    let target = try #require(await center.download(download, decideDestinationUsing: response, suggestedFilename: name))
    try Data(count: 512).write(to: target)
    center.downloadDidFinish(download)
    #expect(offered == (isPass ? [target] : []))
  }

  private let regular = WalletQueue.Offer(file: URL(filePath: "/card.pkpass"), isPrivate: false)
  private let hidden = WalletQueue.Offer(file: URL(filePath: "/private.pkpass"), isPrivate: true)

  @Test func `a pass waits until Ardia is active and its sheet then stays`() {
    var queue = WalletQueue()
    queue.add(regular)
    #expect(queue.next(isActive: false, showsPrivate: false) == .keep)
    #expect(queue.next(isActive: true, showsPrivate: false) == .show(regular))
    #expect(queue.next(isActive: false, showsPrivate: false) == .keep)
    #expect(queue.current == regular)
  }

  @Test(arguments: [(false, true), (true, false)])
  func `a private sheet is hidden and comes back`(isActive: Bool, showsPrivate: Bool) {
    var queue = WalletQueue()
    queue.add(hidden)
    #expect(queue.next(isActive: true, showsPrivate: true) == .show(hidden))
    #expect(queue.next(isActive: isActive, showsPrivate: showsPrivate) == .hide)
    #expect(queue.next(isActive: isActive, showsPrivate: showsPrivate) == .keep)
    #expect(queue.next(isActive: true, showsPrivate: true) == .show(hidden))
  }

  @Test func `one sheet at a time and closing it offers the next`() {
    var queue = WalletQueue()
    queue.add(hidden)
    queue.add(regular)
    queue.add(hidden)
    #expect(queue.next(isActive: true, showsPrivate: false) == .show(regular))
    #expect(queue.next(isActive: true, showsPrivate: true) == .keep)
    queue.closed()
    #expect(queue.next(isActive: true, showsPrivate: true) == .show(hidden))
  }

  @Test func `ending the private session drops private passes only`() {
    var queue = WalletQueue()
    queue.add(hidden)
    #expect(queue.next(isActive: true, showsPrivate: true) == .show(hidden))
    queue.add(hidden)
    queue.add(regular)
    let dismissesFirst = queue.forgetPrivate()
    #expect(dismissesFirst)
    #expect(!queue.holdsPrivate)
    #expect(queue.next(isActive: true, showsPrivate: true) == .show(regular))
    let dismissesSecond = queue.forgetPrivate()
    #expect(!dismissesSecond)
  }

  @Test(arguments: [(32 * 1024 * 1024, true), (32 * 1024 * 1024 + 1, false)])
  func `a pass over 32 MiB is not read`(size: Int, fits: Bool) {
    #expect(WalletPass.fits(size) == fits)
  }
}
#endif
