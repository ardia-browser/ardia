import AppIntents
import Foundation
import Synchronization
import Testing

@testable import ArdiaIntegration
@testable import ArdiaSystem

private final class Counter: Sendable {
  private let value = Mutex(0)
  var count: Int { value.withLock { $0 } }
  func bump() { value.withLock { $0 += 1 } }
}

private final class MemoryDefaults: UserDefaultsBox, Sendable {
  private let values = Mutex<[String: Int64]>([:])
  func int64(forKey key: String) -> Int64 { values.withLock { $0[key] ?? 0 } }
  func set(_ value: Int64, forKey key: String) { values.withLock { $0[key] = value } }
}

private enum Macs {
  static let studio = SystemMac(id: "mac-2", name: "Mac Studio", lastSeenMs: 1_000_000)
  static let research = SystemSpace(id: "research", name: "Research", icon: "book", receivers: ["mac-1", "mac-2"])
  static let snapshot = SystemSnapshot(isSyncEnabled: true, macs: [Fixtures.mac, studio], spaces: [Fixtures.work, Fixtures.home, research])

  static func send(
    snapshot: SystemSnapshot = snapshot,
    recents: MemoryRecents = MemoryRecents(),
    outbox: RecordingOutbox = RecordingOutbox(),
    unlocked: Bool = true,
    visible: MacSendPage? = nil,
    nowMs: Int64 = 1_000_000,
    signals: Counter? = nil,
    donations: MemoryDefaults = MemoryDefaults(),
    tabs: [IntentTab] = []
  ) -> MacSend {
    MacSend(
      outbox: outbox,
      recents: recents,
      snapshot: { snapshot },
      unlocked: { unlocked },
      validate: { WebLink.clean($0) },
      currentPage: { visible },
      openTabs: { tabs },
      signal: { signals?.bump() },
      nowMs: { nowMs },
      donations: donations
    )
  }
}

struct MacSpaceChoiceTests {
  @Test func theLastUsedMacAndSpaceComeFirstAndSharedSpacesAppearOnce() {
    let recents = ShareRecents().noting(spaceId: "research", macId: "mac-2", key: "k", atMs: 1)
    let options = MacSpaceChoice.options(in: Macs.snapshot, recents: recents)
    #expect(options.map { $0.id } == ["research", "home", "work"])
    #expect(options.first?.mac.id == "mac-2")
    #expect(options.allSatisfy { $0.macCount == 2 })
  }

  @Test func withoutHistoryTheMacsSelectedSpaceIsTheDefault() {
    #expect(MacSpaceChoice.preferred(in: Fixtures.snapshot, recents: ShareRecents())?.id == "home")
    let used = ShareRecents().noting(spaceId: "work", macId: "mac-1", key: "k", atMs: 1)
    #expect(MacSpaceChoice.preferred(in: Fixtures.snapshot, recents: used)?.id == "work")
  }

  @Test func aMacWithoutSpacesStillTakesPagesAndNoSyncMeansNoTarget() {
    let bare = SystemSnapshot(isSyncEnabled: true, macs: [Fixtures.mac])
    #expect(MacSpaceChoice.target(spaceID: nil, in: bare, recents: ShareRecents()) == MacSendTarget(mac: Fixtures.mac, space: nil))
    #expect(MacSpaceChoice.target(spaceID: "work", in: bare, recents: ShareRecents()) == nil)
    let off = SystemSnapshot(isSyncEnabled: false, macs: [Fixtures.mac], spaces: [Fixtures.work])
    #expect(MacSpaceChoice.target(spaceID: nil, in: off, recents: ShareRecents()) == nil)
  }

  @Test func theLastShareIsReadBackFromTheSendKey() throws {
    let recents = ShareRecents().noting(spaceId: nil, macId: "mac-1", key: ShareRecents.key(url: "https://a.example/x", macId: "mac-1", spaceId: nil), atMs: 7)
    let last = try #require(MacSpaceChoice.lastSend(in: recents))
    #expect(last.macId == "mac-1")
    #expect(last.spaceId == nil)
    #expect(last.url == "https://a.example/x")
    #expect(MacSpaceChoice.lastSend(in: ShareRecents(lastSend: .init(key: "garbage", atMs: 1))) == nil)
  }
}

struct MacSpaceQueryTests {
  @Test func suggestionsListSpacesWithTheLastUsedOneAsDefault() async throws {
    let recents = MemoryRecents(ShareRecents().noting(spaceId: "work", macId: "mac-1", key: "k", atMs: 1))
    let query = MacSpaceEntityQuery(send: Macs.send(recents: recents))
    #expect(try await query.suggestedEntities().map { $0.id } == ["work", "home", "research"])
    #expect(await query.defaultResult()?.id == "work")
    #expect(try await query.entities(matching: "res").map { $0.name } == ["Research"])
    #expect(try await query.entities(for: ["home", "gone"]).map { $0.id } == ["home"])
  }

  @Test func aLockedPhoneNamesNoSpacesButSavedShortcutsStillResolve() async throws {
    let query = MacSpaceEntityQuery(send: Macs.send(unlocked: false))
    #expect(try await query.suggestedEntities().isEmpty)
    #expect(try await query.entities(matching: "work").isEmpty)
    #expect(await query.defaultResult() == nil)
    #expect(try await query.entities(for: ["work"]).map { $0.id } == ["work"])
  }

  @Test func theMacNameShowsOnlyWhenThereIsMoreThanOneMac() async throws {
    let one = try #require(await MacSpaceEntityQuery(send: Macs.send(snapshot: Fixtures.snapshot)).suggestedEntities().first)
    #expect(!one.showsMac)
    let two = try #require(await MacSpaceEntityQuery(send: Macs.send()).suggestedEntities().first)
    #expect(two.showsMac)
    #expect(two.symbol == nil)
  }
}

struct SendToMacTests {
  @Test func aChosenSpaceQueuesThePageForThatSpaceAndBecomesTheShareDefault() async throws {
    let outbox = RecordingOutbox()
    let recents = MemoryRecents()
    let signals = Counter()
    let send = Macs.send(recents: recents, outbox: outbox, signals: signals)
    let receipt = try await send.send(MacSendPage(url: "https://example.com/a", title: "A"), spaceID: "work")
    #expect(outbox.requests == [.sendToMac(url: "https://example.com/a", title: "A", deviceId: "mac-1", spaceId: "work")])
    #expect(receipt.target.space?.id == "work")
    #expect(signals.count == 1)
    #expect(MacSpaceChoice.preferred(in: Fixtures.snapshot, recents: recents.saved)?.id == "work")
  }

  @Test func noSpaceUsesTheDefaultAndARepeatWithinSecondsQueuesOnce() async throws {
    let outbox = RecordingOutbox()
    let send = Macs.send(snapshot: Fixtures.snapshot, outbox: outbox)
    let page = MacSendPage(url: "https://example.com/a", title: "A")
    _ = try await send.send(page, spaceID: nil)
    _ = try await send.send(page, spaceID: nil)
    #expect(outbox.requests == [.sendToMac(url: "https://example.com/a", title: "A", deviceId: "mac-1", spaceId: "home")])
  }

  @Test func failuresSayWhatHappened() async {
    let page = MacSendPage(url: "https://example.com/a", title: "A")
    await #expect(throws: MacSendFailure.spaceGone) { try await Macs.send().send(page, spaceID: "deleted") }
    await #expect(throws: MacSendFailure.notPaired) { try await Macs.send(snapshot: .empty).send(page, spaceID: nil) }
    await #expect(throws: MacSendFailure.notPaired) { try await Macs.send(snapshot: .empty).send(page, spaceID: "work") }
    await #expect(throws: MacSendFailure.outboxFull) {
      try await Macs.send(outbox: RecordingOutbox(fails: true, failure: .full)).send(page, spaceID: nil)
    }
    await #expect(throws: MacSendFailure.notQueued) { try await Macs.send(outbox: RecordingOutbox(fails: true)).send(page, spaceID: nil) }
  }

  @Test func aMacAwayForADayQueuesInsteadOfClaimingToSend() async throws {
    let send = Macs.send(snapshot: Fixtures.snapshot, nowMs: 1_000_000 + ShareTargets.offlineAfterMs + 1)
    let receipt = try await send.send(MacSendPage(url: "https://example.com/a", title: "A"), spaceID: "work")
    #expect(receipt.isWaiting)
    #expect(String(localized: SendToMacIntent.message(for: receipt)) == "Queued for Work. It sends when MacBook Pro is back online.")
  }

  @Test func withoutAPageTheVisibleNormalPageIsSentAndUnsafeLinksAreRefused() throws {
    let visible = MacSendPage(url: "https://example.com/story", title: "Story")
    let send = Macs.send(visible: visible)
    #expect(try send.page(for: nil) == visible)
    #expect(try send.page(for: URL(string: "https://example.com/story")) == visible)
    #expect(try send.page(for: URL(string: "https://other.example/x")) == MacSendPage(url: "https://other.example/x", title: "other.example"))
    #expect(throws: MacSendFailure.noPage) { try Macs.send().page(for: nil) }
    #expect(throws: MacSendFailure.noPage) { try send.page(for: URL(string: "javascript:alert(1)")) }
    #expect(throws: MacSendFailure.noPage) { try send.page(for: URL(string: "file:///etc/hosts")) }
  }

  @Test func sendingNeedsAnUnlockedPhone() {
    #expect(SendToMacIntent.authenticationPolicy == .requiresLocalDeviceAuthentication)
  }
}

struct SendTabsToMacTests {
  private let open = [
    IntentTab(id: "a1", title: "Story", url: "https://example.com/story#top", lastActiveMs: 1),
    IntentTab(id: "b2", title: "", url: "https://docs.example/guide", lastActiveMs: 2),
    IntentTab(id: "c3", title: "Same Story", url: "https://example.com/story#top", lastActiveMs: 3),
    IntentTab(id: "d4", title: "Script", url: "javascript:alert(1)", lastActiveMs: 4),
  ]

  @Test func openTabsGoOutInOneBatchInTheOrderChosenWithoutRepeatsOrClosedTabs() async throws {
    let outbox = RecordingOutbox()
    let signals = Counter()
    let send = Macs.send(snapshot: Fixtures.snapshot, outbox: outbox, signals: signals, tabs: open)
    let pages = try send.pages(for: ["B2", "a1", "closed", "c3", "d4"])
    let receipt = try await send.sendAll(pages, spaceID: "work")
    #expect(outbox.requests == [
      .sendToMac(url: "https://docs.example/guide", title: "docs.example", deviceId: "mac-1", spaceId: "work"),
      .sendToMac(url: "https://example.com/story#top", title: "Story", deviceId: "mac-1", spaceId: "work"),
    ])
    #expect(signals.count == 1)
    #expect(String(localized: SendTabsToMacIntent.message(for: receipt)) == "Sending 2 tabs to Work on MacBook Pro.")
    _ = try await send.sendAll(pages, spaceID: "work")
    #expect(outbox.requests.count == 2)
  }

  @Test func nothingSendableOrTooManyTabsSaySo() async {
    let send = Macs.send(tabs: open)
    #expect(throws: MacSendFailure.noTabs) { try send.pages(for: ["d4", "closed"]) }
    #expect(throws: MacSendFailure.tooManyTabs) { try send.pages(for: (0...MacSend.mostTabs).map { "t\($0)" }) }
    let pages = [MacSendPage(url: "https://example.com/a", title: "A")]
    await #expect(throws: MacSendFailure.outboxFull) {
      try await Macs.send(outbox: RecordingOutbox(fails: true, failure: .full)).sendAll(pages, spaceID: nil)
    }
  }

  @Test func oneTabReadsLikeSendingAPageAndSendingNeedsAnUnlockedPhone() async throws {
    let send = Macs.send(snapshot: Fixtures.snapshot, tabs: open)
    let receipt = try await send.sendAll(try send.pages(for: ["a1"]), spaceID: nil)
    #expect(String(localized: SendTabsToMacIntent.message(for: receipt)) == "Sending to Home on MacBook Pro.")
    #expect(SendTabsToMacIntent.authenticationPolicy == .requiresLocalDeviceAuthentication)
  }
}

struct SendToMacDonationTests {
  @Test func aShareSheetSendIsDonatedOnceWithItsSpace() async throws {
    let key = ShareRecents.key(url: "https://example.com/a", macId: "mac-1", spaceId: "work")
    let recents = MemoryRecents(ShareRecents().noting(spaceId: "work", macId: "mac-1", key: key, atMs: 5))
    let send = Macs.send(recents: recents)
    let intent = try #require(await send.intentForLatestShare())
    #expect(intent.page == URL(string: "https://example.com/a"))
    #expect(intent.space?.id == "work")
    #expect(await send.intentForLatestShare() == nil)
  }

  @Test func aSendFromSiriIsNotDonatedAgain() async throws {
    let recents = MemoryRecents()
    let send = Macs.send(recents: recents)
    _ = try await send.send(MacSendPage(url: "https://example.com/a", title: "A"), spaceID: "work")
    #expect(await send.intentForLatestShare() == nil)
  }
}
