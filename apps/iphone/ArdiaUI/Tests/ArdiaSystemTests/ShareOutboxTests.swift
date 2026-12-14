import ArdiaSystem
import Foundation
import Testing

struct ShareOutboxTests {
  @Test func sendingToASpaceQueuesOneSendToMacItem() async {
    let outbox = RecordingOutbox()
    var signals = 0
    let model = Fixtures.model(outbox: outbox, signals: { signals += 1 })
    model.show(Fixtures.page, snapshot: Fixtures.snapshot)
    model.select(Fixtures.work)
    await model.send()
    #expect(outbox.requests == [.sendToMac(url: "https://example.com/a", title: "Example", deviceId: "mac-1", spaceId: "work")])
    #expect(signals == 1)
    #expect(model.done == .space("work"))
    #expect(model.completions == 1)
  }

  @Test func sendingToASpacelessMacLeavesTheSpaceEmpty() async {
    let outbox = RecordingOutbox()
    let model = Fixtures.model(outbox: outbox)
    model.show(Fixtures.page, snapshot: SystemSnapshot(isSyncEnabled: true, macs: [Fixtures.mac]))
    #expect(model.spaces.isEmpty)
    #expect(model.space == nil)
    await model.send()
    #expect(outbox.requests == [.sendToMac(url: "https://example.com/a", title: "Example", deviceId: "mac-1", spaceId: nil)])
    #expect(model.done == .mac("mac-1"))
  }

  @Test func aRepeatWithinTenSecondsIsNotQueuedAgain() async {
    let outbox = RecordingOutbox()
    let recents = MemoryRecents()
    let first = Fixtures.model(outbox: outbox, recents: recents, nowMs: 1_000_000)
    first.show(Fixtures.page, snapshot: Fixtures.snapshot)
    first.select(Fixtures.work)
    await first.send()
    let second = Fixtures.model(outbox: outbox, recents: recents, nowMs: 1_005_000)
    second.show(Fixtures.page, snapshot: Fixtures.snapshot)
    #expect(second.space == Fixtures.work)
    await second.send()
    let third = Fixtures.model(outbox: outbox, recents: recents, nowMs: 1_011_000)
    third.show(Fixtures.page, snapshot: Fixtures.snapshot)
    await third.send()
    #expect(outbox.requests.count == 2)
    #expect(second.done == .space("work"))
  }

  @Test func addToPhoneCarriesTheChosenSpace() async {
    let outbox = RecordingOutbox()
    let model = Fixtures.model(outbox: outbox)
    model.show(Fixtures.page, snapshot: Fixtures.snapshot)
    await model.addToPhone(Fixtures.home)
    #expect(outbox.requests == [.addTab(url: "https://example.com/a", title: "Example", spaceId: "home")])
    #expect(model.done == .phone)
  }

  @Test func addToPhoneWithoutSyncHasNoSpace() async {
    let outbox = RecordingOutbox()
    let model = Fixtures.model(outbox: outbox)
    model.show(Fixtures.page, snapshot: .empty)
    #expect(model.phoneSpaces.isEmpty)
    await model.addToPhone(model.phoneSpaces.first)
    #expect(outbox.requests == [.addTab(url: "https://example.com/a", title: "Example", spaceId: nil)])
  }

  @Test func openInArdiaQueuesNothingWhenTheAppOpens() async {
    let outbox = RecordingOutbox()
    let model = Fixtures.model(outbox: outbox, opens: true)
    model.show(Fixtures.page, snapshot: Fixtures.snapshot)
    await model.openInArdia()
    #expect(outbox.requests.isEmpty)
    #expect(model.opensLater == false)
  }

  @Test func openInArdiaQueuesTheLinkWhenTheAppCannotOpen() async {
    let outbox = RecordingOutbox()
    let model = Fixtures.model(outbox: outbox, opens: false)
    model.show(Fixtures.page, snapshot: Fixtures.snapshot)
    await model.openInArdia()
    #expect(outbox.requests == [.open(url: "https://example.com/a")])
    #expect(model.opensLater)
    #expect(model.done == .open)
  }

  @Test func aFailedWriteShowsCouldNotSaveAndAllowsAnotherTry() async {
    let outbox = RecordingOutbox(fails: true)
    let recents = MemoryRecents()
    let model = Fixtures.model(outbox: outbox, recents: recents)
    model.show(Fixtures.page, snapshot: Fixtures.snapshot)
    await model.send()
    #expect(model.saveNote == .couldNotSave)
    #expect(model.failures == 1)
    #expect(model.completions == 0)
    #expect(!model.isBusy)
    #expect(recents.saved.lastSend == nil)
    outbox.recover()
    await model.send()
    #expect(outbox.requests.count == 1)
    #expect(model.saveNote == nil)
    #expect(model.isFinished)
  }

  @Test func aFullOutboxAsksThePersonToOpenArdia() async {
    let model = Fixtures.model(outbox: RecordingOutbox(fails: true, failure: .full))
    model.show(Fixtures.page, snapshot: Fixtures.snapshot)
    await model.send()
    #expect(model.saveNote == .tooManyWaiting)
    #expect(String(localized: ShareNote.tooManyWaiting.detail) == "Too many pages are waiting. Open Ardia and try again.")
  }

  @Test func otherFailuresKeepTheGenericNote() {
    #expect(ShareNote(failure: .full) == .tooManyWaiting)
    #expect(ShareNote(failure: .refused) == .couldNotSave)
    #expect(ShareNote(failure: .unavailable) == .couldNotSave)
    #expect(ShareNote(failure: nil) == .couldNotSave)
  }

  @Test func nothingIsQueuedOnceFinishedOrWhileAWriteIsInFlight() async {
    let outbox = RecordingOutbox()
    let model = Fixtures.model(outbox: outbox)
    model.show(Fixtures.page, snapshot: Fixtures.snapshot)
    async let first: Void = model.send()
    async let second: Void = model.addToPhone(nil)
    _ = await (first, second)
    await model.send()
    model.select(Fixtures.work)
    #expect(outbox.requests.count == 1)
    #expect(model.space == Fixtures.home)
  }

  @Test func refusedAndEmptySharesQueueNothing() async {
    let outbox = RecordingOutbox()
    for item in [SharedItem(content: .refused(scheme: "javascript")), SharedItem(content: .nothing)] {
      let model = Fixtures.model(outbox: outbox)
      model.show(item, snapshot: Fixtures.snapshot)
      await model.send()
      await model.addToPhone(nil)
      #expect(model.status == nil)
      #expect(!model.hasPage)
    }
    #expect(outbox.requests.isEmpty)
  }

  @Test func severalLinksStartOnTheFirstAndCanSwitchBetweenThem() async {
    let outbox = RecordingOutbox()
    let model = Fixtures.model(outbox: outbox)
    let first = CheckedLink(url: "https://a.example/", host: "a.example")
    let second = CheckedLink(url: "https://b.example/", host: "b.example")
    model.show(SharedItem(content: .links([first, second])), snapshot: Fixtures.snapshot)
    #expect(model.item.link == first)
    model.choose(second)
    model.choose(CheckedLink(url: "https://elsewhere.example/", host: "elsewhere.example"))
    model.choose(first)
    model.choose(second)
    #expect(model.links == [first, second])
    await model.addToPhone(nil)
    #expect(outbox.requests == [.addTab(url: "https://b.example/", title: "", spaceId: nil)])
  }

  @Test func theLastUsedSpaceIsPreselectedAndASpaceTheMacDoesNotReceiveCannotBeChosen() async {
    let outbox = RecordingOutbox()
    let recents = MemoryRecents(ShareRecents().noting(spaceId: "work", macId: "mac-1", key: "k", atMs: 1))
    let model = Fixtures.model(outbox: outbox, recents: recents)
    model.show(Fixtures.page, snapshot: Fixtures.snapshot)
    #expect(model.space == Fixtures.work)
    model.select(SystemSpace(id: "elsewhere", name: "Elsewhere", receivers: []))
    #expect(model.space == Fixtures.work)
    model.select(Fixtures.home)
    await model.send()
    #expect(outbox.requests == [.sendToMac(url: "https://example.com/a", title: "Example", deviceId: "mac-1", spaceId: "home")])
    #expect(recents.saved.uses.first?.spaceId == "home")
  }

  @Test func theOutboxIsWrittenOffTheMainThread() async {
    let outbox = RecordingOutbox()
    let model = Fixtures.model(outbox: outbox)
    model.show(Fixtures.page, snapshot: Fixtures.snapshot)
    await model.send()
    #expect(outbox.wroteOnMainThread == [false])
  }

  @Test func switchingMacsPicksThatMacsFirstSpace() {
    let studio = SystemMac(id: "mac-2", name: "Mac Studio")
    let lab = SystemSpace(id: "lab", name: "Lab", receivers: ["mac-2"])
    let snapshot = SystemSnapshot(isSyncEnabled: true, macs: [Fixtures.mac, studio], spaces: [Fixtures.work, lab])
    let model = Fixtures.model()
    model.show(Fixtures.page, snapshot: snapshot)
    #expect(model.space == Fixtures.work)
    model.macId = "mac-2"
    #expect(model.space == lab)
  }

  @Test func aSpaceTheMacDoesNotReceiveIsRefused() {
    let other = SystemSpace(id: "other", name: "Other", receivers: [])
    #expect(ShareOutboxPlan.send(Fixtures.page, to: Fixtures.mac, space: other) == nil)
  }

  @Test func plannedTitlesAreFlattenedAndCapped() throws {
    let item = SharedItem(content: Fixtures.page.content, title: "Line\none\u{202E}" + String(repeating: "x", count: 900))
    let request = try #require(ShareOutboxPlan.add(item, space: nil))
    guard case .addTab(_, let title, _) = request else {
      Issue.record("expected addTab")
      return
    }
    #expect(title.count == LinkRules.longestTitle)
    #expect(!title.contains("\n"))
    #expect(!title.unicodeScalars.contains("\u{202E}"))
  }

  @Test func statusNotesFollowPairingNetworkAndLastSeen() {
    let paired = Fixtures.model(nowMs: 1_000_000)
    paired.show(Fixtures.page, snapshot: .empty)
    #expect(paired.status == .notPaired)
    let offline = Fixtures.model(nowMs: 1_000_000)
    offline.show(Fixtures.page, snapshot: Fixtures.snapshot)
    offline.setOffline(true)
    #expect(offline.status == .noNetwork)
    let stale = Fixtures.model(nowMs: 1_000_000 + ShareTargets.offlineAfterMs + 1)
    stale.show(Fixtures.page, snapshot: Fixtures.snapshot)
    #expect(stale.status == .macOffline)
  }

  @Test func actionOpensWithoutQueueingWhenTheAppOpens() async throws {
    let outbox = RecordingOutbox()
    let opened = OpenedLinks()
    let result = await ActionOpenFlow.run(Fixtures.page, open: { opened.add($0) }, outbox: outbox, signal: {})
    #expect(result == nil)
    #expect(outbox.requests.isEmpty)
    let url = try #require(opened.links.first)
    #expect(url.absoluteString == "ardiarust://open?url=https%3A%2F%2Fexample.com%2Fa")
    let items = URLComponents(url: url, resolvingAgainstBaseURL: false)?.queryItems ?? []
    #expect(!items.contains { $0.name == "key" })
  }

  @Test(arguments: [(true, false, OpenFallback?.some(.opensLater)), (false, true, .couldNotOpen)])
  func actionFallsBackWhenTheAppDoesNotOpen(writes: Bool, fails: Bool, expected: OpenFallback?) async {
    let outbox = RecordingOutbox(fails: fails)
    let result = await ActionOpenFlow.run(Fixtures.page, open: { _ in false }, outbox: outbox, signal: {})
    #expect(result == expected)
    #expect(outbox.requests.count == (writes ? 1 : 0))
  }

  @Test func actionWithAFullOutboxSaysTooManyWaiting() async {
    let result = await ActionOpenFlow.run(Fixtures.page, open: { _ in false }, outbox: RecordingOutbox(fails: true, failure: .full), signal: {})
    #expect(result == .tooManyWaiting)
  }

  @Test func actionWithoutAPageSaysSo() async {
    let result = await ActionOpenFlow.run(SharedItem(content: .nothing), open: { _ in true }, outbox: RecordingOutbox(), signal: {})
    #expect(result == .noWebPage)
  }
}
