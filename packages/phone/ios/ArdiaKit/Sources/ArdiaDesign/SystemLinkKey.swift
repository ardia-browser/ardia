import Darwin
import Foundation
import Security

public enum SystemLinkKey {
  public static let queryName = "key"
  static let fileName = "link-key"
  static let byteCount = 32

  public static var shared: String? {
    SystemStore.shared.flatMap { stored(in: $0.directory) }
  }

  public static func stored(in directory: URL) -> String? {
    let file = directory.appending(path: fileName)
    if let existing = read(file) { return existing }
    guard let fresh = generate() else { return nil }
    do {
      try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
      let staged = directory.appending(path: ".\(fileName)-\(UUID().uuidString)")
      try Data(fresh.utf8).write(to: staged, options: .withoutOverwriting)
      defer { try? FileManager.default.removeItem(at: staged) }
      let claimed = staged.withUnsafeFileSystemRepresentation { source in
        file.withUnsafeFileSystemRepresentation { target in
          guard let source, let target else { return false }
          return link(source, target) == 0
        }
      }
      if claimed { return fresh }
      if let winner = read(file) { return winner }
      try FileManager.default.replaceItemAt(file, withItemAt: staged)
      return read(file)
    } catch {
      return nil
    }
  }

  public static func isSigned(_ url: URL, by key: String?) -> Bool {
    guard let key, let given = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems?.filter({ $0.name == queryName }), given.count == 1,
      let value = given[0].value
    else { return false }
    return matches(Array(value.utf8), Array(key.utf8))
  }

  static func matches(_ given: [UInt8], _ key: [UInt8]) -> Bool {
    guard given.count == key.count else { return false }
    var difference: UInt8 = 0
    for index in key.indices { difference |= given[index] ^ key[index] }
    return difference == 0
  }

  static func read(_ file: URL) -> String? {
    guard let data = try? Data(contentsOf: file), data.count == byteCount * 2,
      let text = String(data: data, encoding: .ascii), text.allSatisfy(\.isHexDigit)
    else { return nil }
    return text
  }

  static func generate() -> String? {
    var bytes = [UInt8](repeating: 0, count: byteCount)
    guard SecRandomCopyBytes(kSecRandomDefault, byteCount, &bytes) == errSecSuccess else { return nil }
    return bytes.map { String(format: "%02x", $0) }.joined()
  }
}

extension SystemLink {
  public func url(signedWith key: String?) -> URL {
    guard let key, var components = URLComponents(url: url, resolvingAgainstBaseURL: false) else { return url }
    components.queryItems = (components.queryItems ?? []) + [URLQueryItem(name: SystemLinkKey.queryName, value: key)]
    return components.url ?? url
  }

  public var signedURL: URL { url(signedWith: SystemLinkKey.shared) }
}
