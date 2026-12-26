import ArdiaCoreKit
import ArdiaLibrary
import ArdiaWeb
import Foundation
import Testing

@testable import ArdiaRuntime

@Suite struct SavedDownloadsTests {
  private func listed(_ saved: [String], recordedAs name: String, state: MobileDownloadState = .finished) throws -> String? {
    let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString, directoryHint: .isDirectory)
    try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: directory) }
    for name in saved { try Data("a".utf8).write(to: directory.appending(path: name)) }
    let record = DownloadRecord(
      id: "a", sourceUrl: "", fileName: cleanFileName(name: name), mimeType: nil, expectedBytes: 1, receivedBytes: 1, state: state,
      failure: nil, startedMs: 1, finishedMs: 2)
    return LiveLibrarySource.item(record, saved: SavedDownloads(directory: directory)).fileURL?.lastPathComponent
  }

  @Test func everyFinishedDownloadHasItsFile() throws {
    let thumbs = String(repeating: "\u{1F44D}\u{1F3FD}", count: 25) + ".txt"
    let accents = String(repeating: "e\u{0301}", count: 70) + ".txt"
    for raw in ["plain.pdf", "two  spaces.txt", "a \u{00A0}b.txt", thumbs, accents] {
      let name = DownloadName.clean(raw)
      #expect(try listed([name, "other.txt"], recordedAs: name) == name)
    }
  }

  @Test func theFileThatHasTheNameWins() throws {
    #expect(try listed(["a  b.txt", "a b.txt"], recordedAs: "a b.txt") == "a b.txt")
    #expect(try listed(["other.txt"], recordedAs: "a b.txt") == nil)
    #expect(try listed(["a  b.txt", "a   b.txt"], recordedAs: "a b.txt") == nil)
    #expect(try listed(["a b.txt"], recordedAs: "a b.txt", state: .failed) == nil)
  }
}
