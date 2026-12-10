import Foundation

public struct UntrustedSite: Hashable, Sendable {
  public let host: String
  public let port: Int
  public let certificate: Data

  public init?(url: URL?, certificate: Data?) {
    guard let url, url.scheme?.lowercased() == "https", let rawHost = url.host(), let host = Self.normalizedHost(rawHost), let certificate, !certificate.isEmpty else { return nil }
    self.host = host
    port = Self.normalizedPort(url.port)
    self.certificate = certificate
  }

  init?(host rawHost: String, port: Int, certificate: Data) {
    guard let host = Self.normalizedHost(rawHost), !certificate.isEmpty else { return nil }
    self.host = host
    self.port = Self.normalizedPort(port)
    self.certificate = certificate
  }

  static func normalizedHost(_ raw: String) -> String? {
    var host = raw.trimmingCharacters(in: .whitespacesAndNewlines).lowercased()
    if host.hasPrefix("["), host.hasSuffix("]") {
      host = String(host.dropFirst().dropLast())
    }
    return host.isEmpty ? nil : host
  }

  static func normalizedPort(_ port: Int?) -> Int {
    guard let port, port > 0 else { return 443 }
    return port
  }
}

public struct CertificateExceptions: Sendable {
  private struct Key: Hashable, Sendable {
    let site: UntrustedSite
    let isPrivate: Bool
  }

  private var allowed: Set<Key> = []

  public init() {}

  public mutating func allow(_ site: UntrustedSite, isPrivate: Bool) {
    allowed.insert(Key(site: site, isPrivate: isPrivate))
  }

  public func allows(host: String, port: Int, certificate: Data?, isPrivate: Bool) -> Bool {
    guard let certificate, let site = UntrustedSite(host: host, port: port, certificate: certificate) else { return false }
    return allowed.contains(Key(site: site, isPrivate: isPrivate))
  }

  public func covers(_ url: URL?, isPrivate: Bool) -> Bool {
    guard let url, url.scheme?.lowercased() == "https", let rawHost = url.host(), let host = UntrustedSite.normalizedHost(rawHost) else { return false }
    let port = UntrustedSite.normalizedPort(url.port)
    return allowed.contains { $0.isPrivate == isPrivate && $0.site.host == host && $0.site.port == port }
  }

  public mutating func forgetPrivate() {
    allowed = allowed.filter { !$0.isPrivate }
  }
}
