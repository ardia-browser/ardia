import CoreTransferable
import Foundation
import UniformTypeIdentifiers

nonisolated public struct UntrustedText: Hashable, Sendable, Transferable {
  public static let longest = 32 * 1024

  public let text: String

  public init(_ raw: String) {
    text = Self.clamp(raw, toUTF8: Self.longest)
  }

  public static var transferRepresentation: some TransferRepresentation {
    ProxyRepresentation(importing: { (url: URL) in UntrustedText(url.absoluteString) })
    DataRepresentation(importedContentType: .plainText) { data in
      UntrustedText(String(decoding: data.prefix(longest), as: UTF8.self))
    }
  }

  static func clamp(_ text: String, toUTF8 limit: Int) -> String {
    guard text.utf8.count > limit else { return text }
    var result = ""
    var used = 0
    for character in text {
      used += character.utf8.count
      if used > limit { break }
      result.append(character)
    }
    return result
  }
}
