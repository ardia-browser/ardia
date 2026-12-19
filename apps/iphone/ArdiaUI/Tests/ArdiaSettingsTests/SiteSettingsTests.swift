import ArdiaShell
import Testing
@testable import ArdiaSettings

@Suite struct SiteSettingsTests {
  @Test func websitesMergeStoredHostsAndExcludePrivatePages() throws {
    let services = DemoSettingsServices()
    services.trustedHosts = ["www.example.com", "other.test"]
    services.sitePermissions = [SitePermissionRow(host: "example.com", kinds: ["camera"])]
    services.siteEntries = ["zoom.test": SiteEntry(pageZoom: 1.5)]
    var page = PageMenuFacts(url: "https://example.com/", title: "", isWebPage: true, site: SiteFacts(host: "example.com"))
    let current = try #require(page.currentSite)
    #expect(services.siteTargets(current: current, matching: "") == [.current(current), .saved("other.test"), .saved("zoom.test")])
    #expect(services.siteTargets(current: current, matching: " ZOOM ") == [.saved("zoom.test")])
    page.site.host = "private.test"
    page.isPrivate = true
    #expect(services.siteTargets(current: page.currentSite, matching: "") == [.saved("example.com"), .saved("other.test"), .saved("zoom.test")])
  }

  @Test func savedSiteChangesStayOnTheChosenHost() {
    let services = DemoSettingsServices()
    services.trustedHosts = ["example.com", "other.test"]
    services.performSavedSiteAction(.setBlockers(true), host: "news.example.com")
    #expect(services.trustedHosts == ["example.com", "other.test"])
    services.performSavedSiteAction(.setBlockers(true), host: "example.com")
    services.performSavedSiteAction(.setDesktopSite(true), host: "example.com")
    services.performSavedSiteAction(.setNightShade(true), host: "example.com")
    services.performSavedSiteAction(.setZoom(percent: 125), host: "example.com")
    #expect(services.trustedHosts == ["other.test"])
    #expect(services.savedSite("example.com", dark: false) == SiteFacts(host: "example.com", nightShade: true, zoomPercent: 125, desktopSite: true))
    #expect(services.savedSite("other.test", dark: false) == SiteFacts(host: "other.test"))
    services.performSavedSiteAction(.setZoom(percent: 100), host: "example.com")
    #expect(services.siteEntries["example.com"] == SiteEntry(desktopSite: true, nightShade: .always))
  }

  @Test func deletingSavedSiteClearsSettingsTrustAndPermissions() async {
    let services = DemoSettingsServices()
    services.siteEntries = [
      "example.com": SiteEntry(pageZoom: 1.25, desktopSite: true, nightShade: .always),
      "keep.test": SiteEntry(pageZoom: 1.5),
    ]
    services.trustedHosts = ["www.example.com", "keep.test"]
    services.sitePermissions = [
      SitePermissionRow(host: "www.example.com", kinds: ["camera", "location"]),
      SitePermissionRow(host: "keep.test", kinds: ["microphone"]),
    ]

    await services.deleteSavedSite("example.com")

    #expect(services.siteEntries["example.com"] == nil)
    #expect(services.siteEntries["keep.test"] == SiteEntry(pageZoom: 1.5))
    #expect(services.trustedHosts == ["keep.test"])
    #expect(services.sitePermissions == [SitePermissionRow(host: "keep.test", kinds: ["microphone"])])
    #expect(services.siteTargets(current: nil, matching: "") == [.saved("keep.test")])
    #expect(services.commands == [.revoke(host: "example.com", kind: nil)])
  }
}
