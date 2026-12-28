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

  @Test func `an offer waits until Ardia is active`() {
    var offers = WalletOffers()
    let offer = WalletOffers.Offer(file: URL(filePath: "/card.pkpass"), isPrivate: false)
    offers.add(offer)
    #expect(offers.take(isActive: false, showingPrivate: false) == nil)
    #expect(offers.take(isActive: true, showingPrivate: false) == offer)
    #expect(offers.take(isActive: true, showingPrivate: false) == nil)
  }

  @Test func `a private pass is never offered over regular browsing or after its session`() {
    var offers = WalletOffers()
    let offer = WalletOffers.Offer(file: URL(filePath: "/card.pkpass"), isPrivate: true)
    offers.add(offer)
    #expect(offers.take(isActive: true, showingPrivate: false) == nil)
    offers.add(offer)
    offers.forgetPrivate()
    #expect(offers.take(isActive: true, showingPrivate: true) == nil)
    offers.add(offer)
    #expect(offers.take(isActive: true, showingPrivate: true) == offer)
  }

  @Test(arguments: [(32 * 1024 * 1024, true), (32 * 1024 * 1024 + 1, false)])
  func `a pass over 32 MiB is not read`(size: Int, fits: Bool) {
    #expect(WalletPass.fits(size) == fits)
  }
}
#endif
