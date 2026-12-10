import Foundation
import Testing
@testable import ArdiaBrowser

@Suite struct CertificateExceptionsTests {
  let leaf = Data([1, 2, 3])
  let other = Data([9, 9, 9])
  let page = URL(string: "https://Self-Signed.example:8443/a")

  @Test func `a site is let through only with the certificate it was refused with`() throws {
    var exceptions = CertificateExceptions()
    exceptions.allow(try #require(UntrustedSite(url: page, certificate: leaf)), isPrivate: false)
    #expect(exceptions.allows(host: "self-signed.example", port: 8443, certificate: leaf, isPrivate: false))
    #expect(!exceptions.allows(host: "self-signed.example", port: 8443, certificate: other, isPrivate: false))
    #expect(!exceptions.allows(host: "self-signed.example", port: 8443, certificate: nil, isPrivate: false))
  }

  @Test func `another port or host isn't covered`() throws {
    var exceptions = CertificateExceptions()
    exceptions.allow(try #require(UntrustedSite(url: page, certificate: leaf)), isPrivate: false)
    #expect(!exceptions.allows(host: "self-signed.example", port: 443, certificate: leaf, isPrivate: false))
    #expect(!exceptions.allows(host: "www.self-signed.example", port: 8443, certificate: leaf, isPrivate: false))
    #expect(exceptions.covers(page, isPrivate: false))
    #expect(!exceptions.covers(URL(string: "https://self-signed.example/a"), isPrivate: false))
  }

  @Test func `an Incognito exception never reaches normal tabs, and goes with the Incognito session`() throws {
    var exceptions = CertificateExceptions()
    exceptions.allow(try #require(UntrustedSite(url: page, certificate: leaf)), isPrivate: true)
    #expect(!exceptions.allows(host: "self-signed.example", port: 8443, certificate: leaf, isPrivate: false))
    #expect(exceptions.allows(host: "self-signed.example", port: 8443, certificate: leaf, isPrivate: true))
    exceptions.forgetPrivate()
    #expect(!exceptions.allows(host: "self-signed.example", port: 8443, certificate: leaf, isPrivate: true))
  }

  @Test func `only an https page with a certificate can be let through`() {
    #expect(UntrustedSite(url: URL(string: "http://self-signed.example/"), certificate: leaf) == nil)
    #expect(UntrustedSite(url: page, certificate: Data()) == nil)
    #expect(UntrustedSite(url: nil, certificate: leaf) == nil)
    var exceptions = CertificateExceptions()
    #expect(!exceptions.allows(host: "", port: 443, certificate: leaf, isPrivate: false))
    #expect(!exceptions.allows(host: "self-signed.example", port: 8443, certificate: Data(), isPrivate: false))
    exceptions.allow(UntrustedSite(url: URL(string: "https://[::1]:8443/a"), certificate: leaf)!, isPrivate: false)
    #expect(exceptions.allows(host: "::1", port: 8443, certificate: leaf, isPrivate: false))
    #expect(exceptions.allows(host: "[::1]", port: 8443, certificate: leaf, isPrivate: false))
    #expect(exceptions.covers(URL(string: "https://[::1]:8443/b"), isPrivate: false))
    #expect(!exceptions.covers(URL(string: "https://[::1]/a"), isPrivate: false))
  }

  @Test func `default port and non-positive protection-space port normalize to 443`() throws {
    var exceptions = CertificateExceptions()
    exceptions.allow(try #require(UntrustedSite(url: URL(string: "https://default-port.example/a"), certificate: leaf)), isPrivate: false)
    #expect(exceptions.allows(host: "default-port.example", port: 443, certificate: leaf, isPrivate: false))
    #expect(exceptions.allows(host: "default-port.example", port: 0, certificate: leaf, isPrivate: false))
    #expect(!exceptions.allows(host: "default-port.example", port: 8443, certificate: leaf, isPrivate: false))
    #expect(exceptions.covers(URL(string: "https://default-port.example:443/b"), isPrivate: false))
    #expect(!exceptions.covers(URL(string: "https://default-port.example:8443/b"), isPrivate: false))
  }

  @Test func `covers keeps Incognito and normal exceptions apart`() throws {
    var exceptions = CertificateExceptions()
    exceptions.allow(try #require(UntrustedSite(url: page, certificate: leaf)), isPrivate: true)
    #expect(!exceptions.covers(page, isPrivate: false))
    #expect(exceptions.covers(page, isPrivate: true))
    exceptions.forgetPrivate()
    #expect(!exceptions.covers(page, isPrivate: true))
  }
}
