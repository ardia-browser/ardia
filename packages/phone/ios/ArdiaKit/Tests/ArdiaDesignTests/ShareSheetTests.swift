import Foundation
import Testing
import UniformTypeIdentifiers

@testable import ArdiaDesign

struct ShareInputTests {
  private func provider(url: String) -> NSItemProvider {
    NSItemProvider(object: URL(string: url)! as NSURL)
  }

  private func provider(text: String) -> NSItemProvider {
    NSItemProvider(object: text as NSString)
  }

  private func provider(page url: String, title: String) -> NSItemProvider {
    let results: NSDictionary = [ShareInput.preprocessingKey: ["url": url, "title": title]]
    return NSItemProvider(item: results, typeIdentifier: UTType.propertyList.identifier)
  }

  @Test func `Safari's page and URL become one page with its title`() async {
    let request = ShareInput.Request(
      providers: [provider(url: "https://en.wikipedia.org/wiki/Lisbon"), provider(page: "https://en.wikipedia.org/wiki/Lisbon", title: "Lisbon - Wikipedia")],
      contextTitle: ""
    )
    let item = await ShareInput.read(request)
    #expect(item == SharedItem(content: .page(URL(string: "https://en.wikipedia.org/wiki/Lisbon")!), title: "Lisbon - Wikipedia"))
    #expect(item.host == "en.wikipedia.org")
  }

  @Test func `a link inside shared text is found, and the rest of the text is the title`() async {
    let item = await ShareInput.read(.init(providers: [provider(text: "Read this https://swift.org/blog/")], contextTitle: ""))
    #expect(item.url == URL(string: "https://swift.org/blog/"))
    #expect(item.title == "Read this")
  }

  @Test func `several links ask which one, capped at ten`() async {
    let text = (1...14).map { "https://example.com/\($0)" }.joined(separator: " ")
    let item = await ShareInput.read(.init(providers: [provider(text: text)], contextTitle: ""))
    guard case .links(let urls) = item.content else { Issue.record("expected links"); return }
    #expect(urls.count == ShareInput.linkLimit)
    #expect(item.choosing(urls[2]).url == URL(string: "https://example.com/3"))
  }

  @Test(arguments: ["javascript:alert(document.cookie)", "file:///etc/passwd", "data:text/html,hi"])
  func `script, file and data links are refused by name`(text: String) async {
    let fromURL = await ShareInput.read(.init(providers: [provider(url: text)], contextTitle: ""))
    let fromText = await ShareInput.read(.init(providers: [provider(text: text)], contextTitle: ""))
    let scheme = String(text.prefix { $0 != ":" })
    #expect(fromURL.content == .refused(scheme))
    #expect(fromText.content == .refused(scheme))
  }

  @Test func `an image or nothing at all is unsupported`() async {
    let image = NSItemProvider(item: Data([0x89, 0x50]) as NSData, typeIdentifier: UTType.png.identifier)
    #expect(await ShareInput.read(.init(providers: [image], contextTitle: "")).content == .nothing)
    #expect(await ShareInput.read(.init(providers: [], contextTitle: "")).content == .nothing)
  }

  @Test func `credentials are stripped and long titles are capped`() async {
    let long = String(repeating: "a", count: 2000)
    let item = await ShareInput.read(.init(providers: [provider(page: "https://user:secret@example.com/a", title: long)], contextTitle: ""))
    #expect(item.url == URL(string: "https://example.com/a"))
    #expect(item.title.count == SharedLink.titleLimit)
  }

  @Test func `plain text is still searchable in Ardia`() async {
    let item = await ShareInput.read(.init(providers: [provider(text: "  coffee near work  ")], contextTitle: ""))
    #expect(item.content == .search("coffee near work"))
    #expect(item.url == nil)
  }

  @Test(arguments: ["   ", "Example title"], ["https://example.com/", "https://example.com/with%20spaces"])
  func `one provider prefers its URL to its plain text`(text: String, address: String) async {
    let itemProvider = provider(text: text)
    let url = URL(string: address)!
    itemProvider.registerObject(url as NSURL, visibility: .all)
    let item = await ShareInput.read(.init(providers: [itemProvider], contextTitle: ""))
    #expect(item.content == .page(url))
  }

  @Test func `plain text is used when the same provider fails to load its URL`() async {
    let itemProvider = provider(text: "coffee near work")
    itemProvider.registerItem(forTypeIdentifier: UTType.url.identifier) { complete, _, _ in
      complete?(nil, NSError(domain: "ShareInputTests", code: 3))
    }
    let item = await ShareInput.read(.init(providers: [itemProvider], contextTitle: ""))
    #expect(item.content == .search("coffee near work"))
  }

  @Test func `a failed or malformed representation falls back to another representation or provider`() async {
    let fallback = provider(url: "https://swift.org/")
    fallback.registerItem(forTypeIdentifier: UTType.propertyList.identifier) { complete, _, _ in
      complete?(nil, NSError(domain: "ShareInputTests", code: 1))
    }
    fallback.registerItem(forTypeIdentifier: UTType.plainText.identifier) { complete, _, _ in
      complete?(nil, NSError(domain: "ShareInputTests", code: 2))
    }
    let failed = NSItemProvider()
    failed.registerItem(forTypeIdentifier: UTType.propertyList.identifier) { complete, _, _ in
      complete?([:] as NSDictionary, nil)
    }
    let item = await ShareInput.read(.init(providers: [failed, fallback], contextTitle: ""))
    #expect(item.url == URL(string: "https://swift.org/"))
  }

  @Test func `a provider that never answers can't hold the sheet past the deadline`() async {
    let stuck = NSItemProvider()
    stuck.registerItem(forTypeIdentifier: UTType.url.identifier) { _, _, _ in }
    let clock = ContinuousClock()
    let started = clock.now
    let item = await ShareInput.read(.init(providers: [stuck, provider(url: "https://swift.org/")], contextTitle: ""), deadline: .milliseconds(200))
    #expect(clock.now - started < .seconds(2))
    #expect(item.url == URL(string: "https://swift.org/"))
  }

  @Test func `oversized text is ignored`() {
    #expect(ShareInput.text(from: String(repeating: "a", count: ShareInput.rawTextLimit + 1)) == nil)
    #expect(ShareInput.text(from: String(repeating: "a", count: ShareInput.textLimit * 2)) == .text(String(repeating: "a", count: ShareInput.textLimit)))
    #expect(ShareInput.text(from: "hi") == .text("hi"))
  }
}

struct ShareTargetsTests {
  private let now = Date(timeIntervalSince1970: 1_800_000_000)

  private var snapshot: SystemSnapshot {
    SystemSnapshot(
      isSyncEnabled: true,
      spaces: [
        SystemSpace(id: "personal", name: "Personal", receivers: ["mac-1"]),
        SystemSpace(id: "work", name: "Work", isSelected: true, receivers: ["mac-1", "mac-2"]),
        SystemSpace(id: "trip", name: "Lisbon Trip", receivers: ["mac-1"]),
      ],
      macs: [SystemMac(id: "mac-1", name: "MacBook Pro", lastSeen: now), SystemMac(id: "mac-2", name: "Studio", lastSeen: now.addingTimeInterval(-3 * 86400))]
    )
  }

  @Test func `Spaces list the most recent first, then the selected one, then the Mac's order`() {
    let mac = snapshot.macs![0]
    #expect(ShareTargets.spaces(for: mac, in: snapshot, recents: ShareRecents()).map(\.id) == ["work", "personal", "trip"])
    let recents = ShareRecents().noting(spaceId: "trip", macId: "mac-1", key: "k", at: now)
    #expect(ShareTargets.spaces(for: mac, in: snapshot, recents: recents).map(\.id) == ["trip", "work", "personal"])
    #expect(ShareTargets.spaces(for: snapshot.macs![1], in: snapshot, recents: recents).map(\.id) == ["work"])
  }

  @Test func `the last Mac used is picked again, and a Mac with no Spaces isn't offered`() {
    var withLonely = snapshot
    withLonely.macs?.append(SystemMac(id: "mac-3", name: "Old iMac"))
    let macs = ShareTargets.macs(in: withLonely)
    #expect(macs.map(\.id) == ["mac-1", "mac-2"])
    #expect(ShareTargets.preferredMac(in: macs, recents: ShareRecents(macId: "mac-2"))?.id == "mac-2")
    #expect(ShareTargets.preferredMac(in: macs, recents: ShareRecents(macId: "gone"))?.id == "mac-1")
    #expect(ShareTargets.macs(in: SystemSnapshot(isSyncEnabled: false, spaces: withLonely.spaces, macs: withLonely.macs)).isEmpty)
  }

  @Test func `an older snapshot without Spaces still offers its Macs`() {
    let old = SystemSnapshot(isSyncEnabled: true, sendTargets: [SystemDevice(id: "mac-1", name: "MacBook Pro", kind: .mac)])
    #expect(ShareTargets.macs(in: old).map(\.id) == ["mac-1"])
  }

  @Test func `search matches names without case or accents, and a Mac unseen for a day is offline`() {
    let spaces = snapshot.spaces!
    #expect(ShareTargets.filter(spaces, query: " lisbon ").map(\.id) == ["trip"])
    #expect(ShareTargets.filter(spaces, query: "").count == 3)
    #expect(!ShareTargets.isOffline(snapshot.macs![0], now: now))
    #expect(ShareTargets.isOffline(snapshot.macs![1], now: now))
  }
}

@MainActor
struct ShareSheetModelTests {
  @Test func `switching Macs clears Space search and shows the new Mac's only Space`() {
    let model = ShareSheetModel(store: nil, open: { _, done in done(false) }, finish: {}, cancel: {})
    let spaces = (1...9).map { SystemSpace(id: "space-\($0)", name: "Space \($0)", receivers: ["mac-1"]) }
    let secondSpace = SystemSpace(id: "personal", name: "Personal", receivers: ["mac-2"])
    let snapshot = SystemSnapshot(
      isSyncEnabled: true,
      spaces: spaces + [secondSpace],
      macs: [SystemMac(id: "mac-1", name: "MacBook Pro"), SystemMac(id: "mac-2", name: "Studio")]
    )
    model.show(.loading, snapshot: snapshot)
    #expect(model.isSearchable)
    model.query = "Space 9"
    #expect(model.visibleSpaces.map(\.id) == ["space-9"])
    model.macId = "mac-2"
    #expect(model.query == "")
    #expect(!model.isSearchable)
    #expect(model.visibleSpaces.map(\.id) == ["personal"])
  }
}

struct ShareTitleTests {
  @Test func `a long Mac name keeps its start and end in the title`() {
    #expect(ShareTargets.titleName("MacBook Pro") == "MacBook Pro")
    let long = "Studio Office Very Long MacBook Pro 16 inch"
    let short = ShareTargets.titleName(long)
    #expect(short.count == ShareTargets.titleNameLimit)
    #expect(short == "Studio Offic\u{2026}Pro 16 inch")
  }

  @Test func `a title containing a credentialed URL drops the username and password`() {
    let raw = "https://alice:secret@example.com/path"
    let expected = "https://example.com/path"
    let page = ShareInput.resolve([.page(url: raw, title: raw)], contextTitle: "")
    let context = ShareInput.resolve([.url(URL(string: raw)!)], contextTitle: "Read \(raw) today")
    #expect(page.url?.absoluteString == expected)
    #expect(page.title.isEmpty)
    #expect(context.url?.absoluteString == expected)
    #expect(context.title == "Read \(expected) today")
  }

  @Test func `titles drop credentials from both the outer URL and nested query URLs`() {
    let title = "https://a:b@example.com/?next=https://c:d@example.net/"
    let item = ShareInput.resolve([.page(url: "https://a:b@example.com/", title: title)], contextTitle: "")
    #expect(item.url?.absoluteString == "https://example.com/")
    #expect(item.title == "https://example.com/?next=https://example.net/")
    for credentials in ["a:b", "c:d"] {
      #expect(item.url?.absoluteString.contains(credentials) == false)
      #expect(!item.title.contains(credentials))
    }
  }

  @Test func `a Space without an icon shows its initial`() {
    #expect(ShareTargets.initial(of: " personal") == "P")
    #expect(ShareTargets.initial(of: "  ") == nil)
  }
}

struct ShareRecentsTests {
  private let at = Date(timeIntervalSince1970: 1_800_000_000)

  private func send(_ page: String, to space: String? = "work") -> SystemInboxItem {
    SystemInboxItem(action: .send(to: SystemDevice(id: "mac-1", name: "Mac", kind: .mac)), url: "https://swift.org/\(page)", title: "", created: at, spaceId: space)
  }

  @Test func `A B A sends the same page to the same destination only once per window`() {
    let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let store = SystemStore(directory: directory)
    let first = send("A")
    let sameSpace = send("B")
    let otherSpace = send("A", to: nil)
    #expect(store.enqueueShareSend(first) { at } == .queued)
    #expect(store.enqueueShareSend(sameSpace) { at.addingTimeInterval(1) } == .queued)
    #expect(store.enqueueShareSend(send("A")) { at.addingTimeInterval(9) } == .duplicate)
    #expect(store.enqueueShareSend(otherSpace) { at.addingTimeInterval(9) } == .queued)
    #expect(store.enqueueShareSend(send("A", to: nil)) { at.addingTimeInterval(9) } == .duplicate)
    #expect(Set(store.pendingInbox().map(\.id)) == [first.id, sameSpace.id, otherSpace.id])
    #expect(store.enqueueShareSend(send("A")) { at.addingTimeInterval(10) } == .queued)
    #expect(store.pendingInbox().count == 4)
  }

  @Test func `a pending send blocks duplicates when writing share recents fails`() throws {
    let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let store = SystemStore(directory: directory)
    try FileManager.default.createDirectory(at: store.shareRecentsURL, withIntermediateDirectories: true)
    #expect(store.enqueueShareSend(send("A")) { at } == .queued)
    #expect(store.loadShareRecents() == ShareRecents())
    #expect(store.enqueueShareSend(send("A")) { at.addingTimeInterval(9) } == .duplicate)
    #expect(store.pendingInbox().count == 1)
    #expect(store.enqueueShareSend(send("A")) { at.addingTimeInterval(10) } == .queued)
    #expect(store.pendingInbox().count == 2)
  }

  @Test func `a timestamp in the future cannot suppress a send`() {
    let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let store = SystemStore(directory: directory)
    #expect(store.enqueueShareSend(send("A")) { at.addingTimeInterval(60) } == .queued)
    #expect(store.enqueueShareSend(send("A")) { at } == .queued)
    #expect(store.enqueueShareSend(send("A")) { at.addingTimeInterval(1) } == .duplicate)
    #expect(store.pendingInbox().count == 2)
  }

  @Test func `recents keep one entry per Space and stay bounded`() {
    var recents = ShareRecents()
    for index in 0..<50 { recents = recents.noting(spaceId: "s\(index % 40)", macId: "mac-1", key: "k", at: at) }
    #expect(recents.uses.count == ShareRecents.limit)
    #expect(Set(recents.uses.map(\.spaceId)).count == recents.uses.count)
  }

  @Test func `concurrent extensions preserve distinct sends and suppress duplicate sends`() async throws {
    let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let store = SystemStore(directory: directory)
    let sends = (0..<16).flatMap { index in (0..<3).map { _ in send("page-\(index)", to: "space-\(index)") } }
    let outcomes = await withTaskGroup(of: Bool.self, returning: [Bool].self) { group in
      for item in sends { group.addTask { store.enqueueShareSend(item) { at } != .failed } }
      var results: [Bool] = []
      for await result in group { results.append(result) }
      return results
    }
    #expect(outcomes.allSatisfy { $0 })
    #expect(store.pendingInbox().count == 16)
    #expect(Set(store.loadShareRecents().uses.map(\.spaceId)) == Set((0..<16).map { "space-\($0)" }))
    try Data(count: ShareRecents.fileSizeLimit + 1).write(to: store.shareRecentsURL)
    #expect(store.loadShareRecents() == ShareRecents())
  }
}

struct ShareOpenHandoffTests {
  @MainActor
  @Test func `signed handoffs and the inbox deduplicate by request even when pages repeat`() throws {
    let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let store = SystemStore(directory: directory)
    let key = try #require(SystemLinkKey.stored(in: directory))
    let at = Date(timeIntervalSince1970: 1_800_000_000)
    let firstPage = try #require(URL(string: "https://example.com/"))
    let otherPage = try #require(URL(string: "https://example.net/"))
    var opens = RecentOpens()
    for (index, url) in [firstPage, otherPage, firstPage].enumerated() {
      let item = SystemInboxItem(action: .open, url: url.absoluteString, title: "", created: at)
      let link = ShareOpenHandoff.link(to: url, id: item.id, key: key)
      let id = try #require(ShareOpenHandoff.requestID(link))
      let now = at.addingTimeInterval(Double(index))
      #expect(SystemLinkKey.isSigned(link, by: key))
      let admitted = opens.admit(id, now: now)
      #expect(admitted)
      #expect(store.enqueue(item))
      let inboxItem = try #require(store.takeOpenInbox(now: now).first)
      #expect(inboxItem.id == id)
      let admittedAgain = opens.admit(inboxItem.id, now: now)
      #expect(!admittedAgain)
      var tampered = try #require(URLComponents(url: link, resolvingAgainstBaseURL: false))
      tampered.queryItems = tampered.queryItems?.map { $0.name == "id" ? URLQueryItem(name: "id", value: UUID().uuidString) : $0 }
      #expect(!SystemLinkKey.isSigned(try #require(tampered.url), by: key))
    }
  }

  @MainActor
  @Test(arguments: [false, true])
  func `the open inbox file is removed only after the system confirms the handoff`(succeeded: Bool) throws {
    let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let store = SystemStore(directory: directory)
    let url = try #require(URL(string: "https://swift.org/"))
    let item = SystemInboxItem(action: .open, url: url.absoluteString, title: "")
    var finishOpen: (@MainActor (Bool) -> Void)?
    var outcome: ShareOpenHandoff.Result?
    ShareOpenHandoff.open(item, store: store, using: { link, complete in
      #expect(SystemLink(link) == .open(url))
      #expect(ShareOpenHandoff.requestID(link) == item.id)
      #expect(SystemLinkKey.isSigned(link, by: SystemLinkKey.stored(in: directory)))
      #expect(ShareOpenHandoff.requestID(SystemLink.open(url).url) == nil)
      finishOpen = complete
    }, done: { outcome = $0 })
    #expect(store.contains(item.id))
    #expect(outcome == nil)
    let complete = try #require(finishOpen)
    complete(succeeded)
    #expect(store.contains(item.id) == !succeeded)
    #expect(outcome == (succeeded ? .opened : .queued))
  }
}

struct InboxAddTests {
  @Test func `a page added to an iPhone Space is kept with its Space, and a hostile Space id is refused`() {
    let directory = FileManager.default.temporaryDirectory.appending(path: UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    let store = SystemStore(directory: directory)
    let added = SystemInboxItem(action: .add, url: "https://swift.org/", title: "Swift", spaceId: "work")
    #expect(store.enqueue(added))
    #expect(store.takeOpenInbox().isEmpty)
    #expect(store.pendingShareAdds() == [added])
    #expect(store.pendingShareAdds() == [added])
    #expect(store.contains(added.id))
    #expect(store.acknowledgeShareAdd(added.id))
    #expect(store.acknowledgeShareAdd(added.id))
    #expect(!store.contains(added.id))
    #expect(!store.hasPendingSends)
    #expect(!store.enqueue(SystemInboxItem(action: .add, url: "https://swift.org/", title: "", spaceId: "../x")))
    #expect(!store.enqueue(SystemInboxItem(action: .add, url: "javascript:alert(1)", title: "")))
  }
}
