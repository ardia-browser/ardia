#if canImport(WebKit)
import ArdiaSystem
import Foundation
import Testing
import WebKit
@testable import ArdiaWeb

@Suite struct DownloadCancelTests {
  @Test func `a Live Activity cancel reaches the running download even when it arrives before the app is ready`() async throws {
    let folder = FileManager.default.temporaryDirectory.appending(path: "ardia-cancel-\(UUID().uuidString)", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    let source = folder.appending(path: "source.bin")
    try Data(count: 64 * 1024).write(to: source)
    let center = DownloadCenter(directory: folder.appending(path: "Downloads", directoryHint: .isDirectory))
    let links = SystemLinkCenter()
    let download = await WKWebView().startDownload(using: URLRequest(url: source))
    center.track(download, isPrivate: false)
    let id = try #require(center.items.first?.id)
    links.cancelDownload(id)
    #expect(center.items.first?.phase == .running)
    center.acceptCancels(from: links)
    #expect(center.items.first?.phase == .failed(.cancelled))
    #expect(center.running.isEmpty)
  }

  @Test func `an Incognito download stays out of Downloads and is deleted when the private session ends`() async throws {
    let folder = FileManager.default.temporaryDirectory.appending(path: "ardia-private-\(UUID().uuidString)", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    let source = folder.appending(path: "report.pdf")
    try Data(count: 4 * 1024).write(to: source)
    let downloads = folder.appending(path: "Downloads", directoryHint: .isDirectory)
    let privateRoot = folder.appending(path: "Private", directoryHint: .isDirectory)
    let leftover = privateRoot.appending(path: "crashed-session/old.pdf")
    try FileManager.default.createDirectory(at: leftover.deletingLastPathComponent(), withIntermediateDirectories: true)
    try Data(count: 8).write(to: leftover)
    let center = DownloadCenter(directory: downloads, privateRoot: privateRoot)
    #expect(!FileManager.default.fileExists(atPath: leftover.path(percentEncoded: false)))
    let download = await WKWebView().startDownload(using: URLRequest(url: source))
    center.track(download, isPrivate: true)
    let response = URLResponse(url: source, mimeType: "application/pdf", expectedContentLength: 4096, textEncodingName: nil)
    let target = try #require(await center.download(download, decideDestinationUsing: response, suggestedFilename: "report.pdf"))
    try Data(count: 4096).write(to: target)
    center.downloadDidFinish(download)
    guard case .finished(let file) = center.items.first?.phase else {
      Issue.record("the download did not finish: \(String(describing: center.items.first?.phase))")
      return
    }
    #expect(file.path(percentEncoded: false).hasPrefix(privateRoot.path(percentEncoded: false)))
    #expect(FileManager.default.fileExists(atPath: file.path(percentEncoded: false)))
    #expect((try? FileManager.default.contentsOfDirectory(atPath: downloads.path(percentEncoded: false))) ?? [] == [])
    center.forgetPrivate()
    #expect(center.items.isEmpty)
    #expect(!FileManager.default.fileExists(atPath: file.path(percentEncoded: false)))
  }

  @Test func `a normal download lands in Downloads and outlives the end of Incognito`() async throws {
    let folder = FileManager.default.temporaryDirectory.appending(path: "ardia-normal-\(UUID().uuidString)", directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: folder) }
    let source = folder.appending(path: "notes.txt")
    try Data(count: 512).write(to: source)
    let downloads = folder.appending(path: "Downloads", directoryHint: .isDirectory)
    let privateRoot = folder.appending(path: "Private", directoryHint: .isDirectory)
    let center = DownloadCenter(directory: downloads, privateRoot: privateRoot)
    let webView = WKWebView()
    let normal = await webView.startDownload(using: URLRequest(url: source))
    let incognito = await webView.startDownload(using: URLRequest(url: source))
    center.track(normal, isPrivate: false)
    center.track(incognito, isPrivate: true)
    let response = URLResponse(url: source, mimeType: "text/plain", expectedContentLength: 512, textEncodingName: nil)
    let target = try #require(await center.download(normal, decideDestinationUsing: response, suggestedFilename: "notes.txt"))
    #expect(target.deletingLastPathComponent().standardizedFileURL == downloads.standardizedFileURL)
    try Data(count: 512).write(to: target)
    center.forgetPrivate()
    #expect(await center.download(incognito, decideDestinationUsing: response, suggestedFilename: "notes.txt") == nil)
    center.downloadDidFinish(normal)
    #expect(center.items.count == 1)
    #expect(center.items.first?.phase == .finished(target))
    #expect(FileManager.default.fileExists(atPath: target.path(percentEncoded: false)))
  }
}
#endif
