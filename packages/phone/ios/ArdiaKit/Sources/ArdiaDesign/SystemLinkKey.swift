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
    do {
      try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
      let lock = directory.appending(path: ".link-key.lock")
      let fd = lock.withUnsafeFileSystemRepresentation { path in
        path.map { Darwin.open($0, O_CREAT | O_RDWR | O_CLOEXEC, 0o600) } ?? -1
      }
      guard fd >= 0 else { return nil }
      defer { Darwin.close(fd) }
      while flock(fd, LOCK_EX) != 0 {
        guard errno == EINTR else { return nil }
      }
      if let existing = read(file) { return existing }
      guard let fresh = generate() else { return nil }
      try Data(fresh.utf8).write(to: file, options: .atomic)
      return fresh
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
