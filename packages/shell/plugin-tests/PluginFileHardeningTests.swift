import XCTest

@testable import ArdiaPluginCore

final class PluginFileHardeningTests: XCTestCase {
  var base = ""
  var root: String { "\(base)/files" }
  var store: PluginFileStore!

  override func setUpWithError() throws {
    let made = FileManager.default.temporaryDirectory.appendingPathComponent("plugin-files-hard-\(UUID().uuidString)", isDirectory: true)
    try FileManager.default.createDirectory(at: made, withIntermediateDirectories: true)
    base = PluginFileStore.realPath(made.path)!
    store = PluginFileStore(root: root, isData: true, quota: PluginFileQuota())
    _ = store.perform(["op": "list"])
  }

  override func tearDownWithError() throws {
    PluginFileStore.commitPoint = nil
    PluginFileStore.mutationPoint = nil
    try? FileManager.default.removeItem(atPath: base)
  }

  func b64(_ text: String) -> String { Data(text.utf8).base64EncodedString() }

  func code(_ reply: [String: Any]) -> String? { reply["ok"] as? Bool == false ? reply["code"] as? String : nil }

  func write(_ path: String, _ text: String, on given: PluginFileStore? = nil) -> [String: Any] {
    (given ?? store).perform(["op": "write", "path": path, "data": b64(text)])
  }

  func identity(_ path: String) throws -> PluginFileIdentity {
    var info = stat()
    XCTAssertEqual(stat(path, &info), 0)
    return PluginFileIdentity(device: Int64(info.st_dev), inode: Int64(info.st_ino))
  }

  func testFirmlinkAliasOfAProtectedFolderIsProtected() throws {
    let data = "\(base)/AppData"
    try FileManager.default.createDirectory(atPath: "\(data)/PluginData", withIntermediateDirectories: true)
    let alias = "/System/Volumes/Data\(data)"
    try XCTSkipUnless(FileManager.default.fileExists(atPath: alias), "no firmlinked data volume here")
    let home = "\(base)/Home"
    XCTAssertTrue(PluginFileStore.isProtected(alias, guarding: [data], home: home))
    XCTAssertTrue(PluginFileStore.isProtected("\(alias)/PluginData", guarding: [data], home: home))
    XCTAssertTrue(PluginFileStore.isProtected("/System/Volumes/Data\(base)", guarding: [data], home: home))
    XCTAssertTrue(PluginFileStore.isProtected("/System/Volumes/Data", guarding: [], home: home))
    XCTAssertTrue(PluginFileStore.isProtected("/System/Volumes/Data/Users", guarding: [], home: home))
    try FileManager.default.createDirectory(atPath: "\(base)/Shared", withIntermediateDirectories: true)
    XCTAssertFalse(PluginFileStore.isProtected("/System/Volumes/Data\(base)/Shared", guarding: [data], home: home))
  }

  func testGrantBoundToItsFolderIdentity() throws {
    let grant = "\(base)/grant"
    try FileManager.default.createDirectory(atPath: grant, withIntermediateDirectories: true)
    let bound = PluginFileStore(root: grant, isData: false, identity: try identity(grant))
    XCTAssertEqual(write("n.md", "x", on: bound)["ok"] as? Bool, true)
    try FileManager.default.moveItem(atPath: grant, toPath: "\(base)/moved")
    try FileManager.default.createDirectory(atPath: grant, withIntermediateDirectories: true)
    XCTAssertEqual(code(write("n.md", "x", on: bound)), "unavailable")
    XCTAssertEqual(code(bound.perform(["op": "list"])), "unavailable")
    XCTAssertFalse(FileManager.default.fileExists(atPath: "\(grant)/n.md"))
  }

  func testIdentityFromSpecIsHonoured() throws {
    let grant = "\(base)/grant"
    try FileManager.default.createDirectory(atPath: grant, withIntermediateDirectories: true)
    let found = try identity(grant)
    XCTAssertEqual(PluginFileIdentity(spec: ["device": found.device, "inode": found.inode]), found)
    XCTAssertNil(PluginFileIdentity(spec: ["device": "1", "inode": 2]))
    XCTAssertNil(PluginFileIdentity(spec: nil))
  }

  func moveOut(_ name: String) -> (String) -> Void {
    let from = "\(root)/\(name)"
    let to = "\(base)/outside-\(name)"
    return { _ in try? FileManager.default.moveItem(atPath: from, toPath: to) }
  }

  func testWriteIntoAFolderMovedOutBeforeTheRenameIsRefused() throws {
    XCTAssertEqual(write("a/keep.md", "k")["ok"] as? Bool, true)
    PluginFileStore.commitPoint = moveOut("a")
    XCTAssertEqual(code(write("a/n.md", "x")), "refused")
    PluginFileStore.commitPoint = nil
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: "\(base)/outside-a"), ["keep.md"])
  }

  func testAppendIntoAFolderMovedOutIsRefused() throws {
    XCTAssertEqual(write("a/keep.md", "k")["ok"] as? Bool, true)
    PluginFileStore.commitPoint = moveOut("a")
    XCTAssertEqual(code(store.perform(["op": "append", "path": "a/log", "data": b64("x")])), "refused")
    PluginFileStore.commitPoint = nil
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: "\(base)/outside-a"), ["keep.md"])
  }

  func testRemoveAndReadInAFolderMovedOutAreRefused() throws {
    XCTAssertEqual(write("a/keep.md", "k")["ok"] as? Bool, true)
    PluginFileStore.commitPoint = moveOut("a")
    XCTAssertEqual(code(store.perform(["op": "remove", "path": "a/keep.md"])), "refused")
    PluginFileStore.commitPoint = nil
    XCTAssertTrue(FileManager.default.fileExists(atPath: "\(base)/outside-a/keep.md"))
    XCTAssertEqual(write("b/keep.md", "k")["ok"] as? Bool, true)
    PluginFileStore.commitPoint = moveOut("b")
    XCTAssertEqual(code(store.perform(["op": "read", "path": "b/keep.md"])), "refused")
  }

  func moveOutAt(_ label: String, _ name: String) -> (String) -> Void {
    let move = moveOut(name)
    return { at in if at == label { move(at) } }
  }

  func outside(_ name: String) throws -> [String] {
    try FileManager.default.contentsOfDirectory(atPath: "\(base)/outside-\(name)").sorted()
  }

  func testAFolderMadeAfterItsParentMovedOutIsTakenBack() throws {
    XCTAssertEqual(write("a/keep.md", "k")["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = moveOutAt("mkdir:new", "a")
    XCTAssertEqual(code(write("a/new/n.md", "x")), "refused")
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(try outside("a"), ["keep.md"])
  }

  func testANewFileRenamedInAfterTheFolderMovedOutIsTakenBack() throws {
    XCTAssertEqual(write("a/keep.md", "k")["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = moveOutAt("write", "a")
    XCTAssertEqual(code(write("a/n.md", "x")), "refused")
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(try outside("a"), ["keep.md"])
  }

  func testAnOverwriteRefusedWhenTheFolderMovedLeavesTheOldFile() throws {
    XCTAssertEqual(write("a/keep.md", "k")["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = moveOutAt("write", "a")
    XCTAssertEqual(code(write("a/keep.md", "changed")), "refused")
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(try outside("a"), ["keep.md"])
    XCTAssertEqual(try String(contentsOfFile: "\(base)/outside-a/keep.md", encoding: .utf8), "k")
  }

  func testAnAppendAfterTheFolderMovedOutIsUndone() throws {
    XCTAssertEqual(write("a/keep.md", "k")["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = moveOutAt("append", "a")
    XCTAssertEqual(code(store.perform(["op": "append", "path": "a/keep.md", "data": b64("more")])), "refused")
    XCTAssertEqual(try String(contentsOfFile: "\(base)/outside-a/keep.md", encoding: .utf8), "k")
    try FileManager.default.moveItem(atPath: "\(base)/outside-a", toPath: "\(root)/a")
    PluginFileStore.mutationPoint = moveOutAt("append", "a")
    XCTAssertEqual(code(store.perform(["op": "append", "path": "a/log", "data": b64("x")])), "refused")
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(try outside("a"), ["keep.md"])
  }

  func testARemoveAfterTheFolderMovedOutPutsTheFileBack() throws {
    XCTAssertEqual(write("a/keep.md", "k")["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = moveOutAt("remove", "a")
    XCTAssertEqual(code(store.perform(["op": "remove", "path": "a/keep.md"])), "refused")
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(try outside("a"), ["keep.md"])
    XCTAssertEqual(store.perform(["op": "remove", "path": "keep-missing.md"])["removed"] as? Bool, false)
    XCTAssertEqual(write("b/gone.md", "g")["ok"] as? Bool, true)
    XCTAssertEqual(store.perform(["op": "remove", "path": "b/gone.md"])["removed"] as? Bool, true, "positive control")
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: "\(root)/b"), [])
  }

  func testStagingAndPublishingAfterTheFolderMovedOutAreUndone() throws {
    XCTAssertEqual(write("a/keep.md", "k")["ok"] as? Bool, true)
    let stage = UUID().uuidString
    PluginFileStore.mutationPoint = moveOutAt("stage", "a")
    XCTAssertEqual(code(store.perform(["op": "stage", "path": "a/x.zip", "stage": stage, "data": b64("part"), "first": true])), "refused")
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(try outside("a"), ["keep.md"])
    try FileManager.default.moveItem(atPath: "\(base)/outside-a", toPath: "\(root)/a")
    let staged = store.perform(["op": "stage", "path": "a/x.zip", "stage": stage, "data": b64("part"), "first": true])
    XCTAssertEqual(staged["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = moveOutAt("publish", "a")
    XCTAssertEqual(code(store.perform(["op": "publish", "path": "a/x.zip", "stage": stage, "stageIdentity": ["device": staged["device"] as Any, "inode": staged["inode"] as Any]])), "refused")
    PluginFileStore.mutationPoint = nil
    XCTAssertFalse(try outside("a").contains("x.zip"))
  }

  func gatedStore(_ access: PluginFileAccess, operation: String? = nil) -> PluginFileStore {
    var gated = PluginFileStore(root: root, isData: true, quota: PluginFileQuota())
    gated.gate = access.gate(ticket: access.ticket(), plugin: "p", root: nil, operation: operation)
    return gated
  }

  func testNoWriteLandsAfterARevokeIsAcknowledged() throws {
    let access = PluginFileAccess()
    let gated = gatedStore(access)
    let order = NSLock()
    var landedAtAck: Bool?
    let acknowledged = expectation(description: "acknowledged")
    PluginFileStore.mutationPoint = { label in
      guard label == "rename" else { return }
      access.revoke(plugin: "p", root: nil) { _, _ in
        let landed = FileManager.default.fileExists(atPath: "\(self.root)/racing.md")
        order.withLock { landedAtAck = landed }
        acknowledged.fulfill()
      }
      Thread.sleep(forTimeInterval: 0.2)
    }
    XCTAssertEqual(write("racing.md", "x", on: gated)["ok"] as? Bool, true, "a write admitted before the revoke finishes inside the gate")
    PluginFileStore.mutationPoint = nil
    wait(for: [acknowledged], timeout: 5)
    XCTAssertEqual(order.withLock { landedAtAck }, true, "the revoke is acknowledged only once the admitted write has fully landed")
    XCTAssertEqual(code(write("after.md", "x", on: gated)), "refused", "nothing is admitted after the revoke")
    XCTAssertFalse(FileManager.default.fileExists(atPath: "\(root)/after.md"))
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: root).filter { $0.contains(".ardia-") }, [], "no temporary file of a refused write is left")
  }

  func testARevokeRecordedBeforeAdmissionRefusesTheWriteEvenBeforeItsAck() throws {
    let access = PluginFileAccess()
    let gated = gatedStore(access)
    PluginFileStore.commitPoint = { label in if label == "temporary" { access.revoke(plugin: "p", root: nil) } }
    XCTAssertEqual(code(write("late.md", "x", on: gated)), "refused")
    PluginFileStore.commitPoint = nil
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: root).filter { $0 == "late.md" || $0.contains(".ardia-") }, [])
  }

  func testAnOperationRevocationIsRetiredOnlyByTheMarkerAfterItsAck() throws {
    let access = PluginFileAccess()
    let acknowledged = expectation(description: "acknowledged")
    var revocation: PluginFileAccess.Revocation?
    access.revoke(plugin: "p", root: PluginFileAccess.operationPrefix + UUID().uuidString) { done, _ in
      revocation = done
      acknowledged.fulfill()
    }
    wait(for: [acknowledged], timeout: 5)
    XCTAssertEqual(access.revokedCount, 1, "the drain alone retires nothing")
    access.retire(revocation!)
    XCTAssertEqual(access.revokedCount, 0)
    let grant = access.revoke(plugin: "p", root: "/a/grant")
    access.retire(grant)
    XCTAssertEqual(access.revokedCount, 1, "a grant's revocation is never retired")
  }

  func testADrainWaitsOnlyForThatPluginsAdmittedWorkAndGivesUpAtItsDeadline() throws {
    let access = PluginFileAccess()
    let release = DispatchSemaphore(value: 0)
    let started = DispatchSemaphore(value: 0)
    DispatchQueue.global().async {
      _ = access.commit(ticket: access.ticket(), plugin: "other", root: nil, operation: nil) {
        started.signal()
        release.wait()
      }
    }
    started.wait()
    let fast = expectation(description: "p drained")
    access.revoke(plugin: "p", root: nil, deadline: 5) { _, drained in
      XCTAssertTrue(drained, "another plugin's stuck change doesn't hold up this plugin's revoke")
      fast.fulfill()
    }
    wait(for: [fast], timeout: 2)
    let slow = expectation(description: "other gave up")
    let begun = Date()
    access.revoke(plugin: "other", root: nil, deadline: 0.3) { _, drained in
      XCTAssertFalse(drained, "a change still stuck after the deadline is reported")
      XCTAssertLessThan(Date().timeIntervalSince(begun), 2)
      slow.fulfill()
    }
    wait(for: [slow], timeout: 3)
    XCTAssertFalse(access.allows(access.ticket() - 1, plugin: "other", root: nil), "the revocation stays recorded")
    release.signal()
  }

  func aclText(_ path: String) -> String? {
    guard let acl = acl_get_link_np(path, ACL_TYPE_EXTENDED) else { return nil }
    defer { acl_free(UnsafeMutableRawPointer(acl)) }
    guard let text = acl_to_text(acl, nil) else { return nil }
    defer { acl_free(UnsafeMutableRawPointer(text)) }
    return String(cString: text)
  }

  func testAnOverwriteKeepsTheFilesAccessList() throws {
    let grant = "\(base)/grant"
    try FileManager.default.createDirectory(atPath: grant, withIntermediateDirectories: true)
    let granted = PluginFileStore(root: grant, isData: false, identity: try identity(grant))
    XCTAssertEqual(write("shared.md", "v1", on: granted)["ok"] as? Bool, true)
    let chmod = Process()
    chmod.executableURL = URL(fileURLWithPath: "/bin/chmod")
    chmod.arguments = ["+a", "everyone allow read,readattr,readextattr,readsecurity", "\(grant)/shared.md"]
    try chmod.run()
    chmod.waitUntilExit()
    let before = try XCTUnwrap(aclText("\(grant)/shared.md"), "the test file has an access list")
    XCTAssertEqual(write("shared.md", "v2", on: granted)["ok"] as? Bool, true)
    XCTAssertEqual(try String(contentsOfFile: "\(grant)/shared.md", encoding: .utf8), "v2")
    XCTAssertEqual(aclText("\(grant)/shared.md"), before, "the replacement carries the same access list")
    let deny = Process()
    deny.executableURL = URL(fileURLWithPath: "/bin/chmod")
    deny.arguments = ["+a", "everyone deny delete", "\(grant)/shared.md"]
    try deny.run()
    deny.waitUntilExit()
    XCTAssertEqual(code(write("shared.md", "v3", on: granted)), "unavailable", "a file whose access list forbids replacing it isn't replaced")
    XCTAssertEqual(try String(contentsOfFile: "\(grant)/shared.md", encoding: .utf8), "v2")
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: grant).filter { $0.contains(".ardia-") }, [])
    let clear = Process()
    clear.executableURL = URL(fileURLWithPath: "/bin/chmod")
    clear.arguments = ["-N", "\(grant)/shared.md"]
    try clear.run()
    clear.waitUntilExit()
  }

  func testADestinationThatChangesBeforeTheRenameIsLeftAlone() throws {
    XCTAssertEqual(write("doc.md", "old")["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = { label in if label == "rename" { chmod("\(self.root)/doc.md", 0o640) } }
    XCTAssertEqual(code(write("doc.md", "new")), "refused")
    PluginFileStore.mutationPoint = { label in
      guard label == "rename" else { return }
      try? FileManager.default.removeItem(atPath: "\(self.root)/doc.md")
      try? "swapped".write(toFile: "\(self.root)/doc.md", atomically: false, encoding: .utf8)
    }
    XCTAssertEqual(code(write("doc.md", "new")), "refused", "a different file at the name isn't given the old one's metadata or replaced")
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(try String(contentsOfFile: "\(root)/doc.md", encoding: .utf8), "swapped")
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: root).filter { $0.contains(".ardia-") }, [])
  }

  func testAFilePublishedAtANewNameRightBeforeTheRenameIsNeverReplaced() throws {
    PluginFileStore.mutationPoint = { label in
      guard label == "publish" else { return }
      try? "theirs".write(toFile: "\(self.root)/fresh.md", atomically: false, encoding: .utf8)
    }
    XCTAssertNotEqual(write("fresh.md", "mine")["ok"] as? Bool, true, "the write doesn't claim success over a file it didn't target")
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(try String(contentsOfFile: "\(root)/fresh.md", encoding: .utf8), "theirs")
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: root).filter { $0.contains(".ardia-") }, [])
  }

  func testAFileSwappedInRightBeforeTheRenameIsKeptAndTheWriteRefused() throws {
    XCTAssertEqual(write("doc.md", "original")["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = { label in
      guard label == "publish" else { return }
      try? FileManager.default.removeItem(atPath: "\(self.root)/doc.md")
      try? "theirs".write(toFile: "\(self.root)/doc.md", atomically: false, encoding: .utf8)
    }
    XCTAssertEqual(code(write("doc.md", "mine")), "refused")
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(try String(contentsOfFile: "\(root)/doc.md", encoding: .utf8), "theirs", "the competing file is never destroyed")
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: root).filter { $0.contains(".ardia-") || $0.contains("kept by Ardia") }, [])
  }

  func testAReplacementNeverGetsAnAccessListTheOriginalDidntHave() throws {
    let grant = "\(base)/inherit"
    try FileManager.default.createDirectory(atPath: grant, withIntermediateDirectories: true)
    let granted = PluginFileStore(root: grant, isData: false, identity: try identity(grant))
    XCTAssertEqual(write("plain.md", "v1", on: granted)["ok"] as? Bool, true)
    let inherit = Process()
    inherit.executableURL = URL(fileURLWithPath: "/bin/chmod")
    inherit.arguments = ["+a", "everyone allow read,write,file_inherit", grant]
    try inherit.run()
    inherit.waitUntilExit()
    XCTAssertNil(aclText("\(grant)/plain.md"), "the original has no access list")
    XCTAssertEqual(write("plain.md", "v2", on: granted)["ok"] as? Bool, true)
    XCTAssertEqual(try String(contentsOfFile: "\(grant)/plain.md", encoding: .utf8), "v2")
    XCTAssertNil(aclText("\(grant)/plain.md"), "the inherited access list is stripped, so the replacement has no more access than the original")
    let clear = Process()
    clear.executableURL = URL(fileURLWithPath: "/bin/chmod")
    clear.arguments = ["-N", grant]
    try clear.run()
    clear.waitUntilExit()
  }

  func testARecoveryNameIsVisibleAndNeverReused() {
    let first = PluginFileStore.recoveryName(for: ".hidden.md")
    let second = PluginFileStore.recoveryName(for: ".hidden.md")
    XCTAssertFalse(first.hasPrefix("."), "a dot file is kept under a visible name")
    XCTAssertTrue(first.hasPrefix("hidden.md (kept by Ardia "))
    XCTAssertNotEqual(first, second)
    XCTAssertLessThanOrEqual(PluginFileStore.recoveryName(for: String(repeating: "x", count: 255)).utf8.count, PluginFileStore.maxSegmentBytes)
  }

  func testRemovingAFolderHappensInPlaceAndANonEmptyOneStaysVisible() throws {
    XCTAssertEqual(write("box/inside.md", "kept")["ok"] as? Bool, true)
    XCTAssertEqual(code(store.perform(["op": "remove", "path": "box"])), "refused")
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: root).sorted(), ["box"], "the folder keeps its own name; nothing is renamed away")
    XCTAssertEqual(try String(contentsOfFile: "\(root)/box/inside.md", encoding: .utf8), "kept")
    XCTAssertEqual(store.perform(["op": "remove", "path": "box/inside.md"])["removed"] as? Bool, true)
    XCTAssertEqual(store.perform(["op": "remove", "path": "box"])["removed"] as? Bool, true, "positive control: an empty folder goes")
  }

  func testAFileThatCantGoBackUnderItsNameIsKeptUnderAVisibleRecoveryName() throws {
    XCTAssertEqual(write("a/keep.md", "user data")["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = { label in
      guard label == "removing" else { return }
      try? FileManager.default.moveItem(atPath: "\(self.root)/a", toPath: "\(self.base)/outside-a")
      try? "squatter".write(toFile: "\(self.base)/outside-a/keep.md", atomically: false, encoding: .utf8)
    }
    let reply = store.perform(["op": "remove", "path": "a/keep.md"])
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(code(reply), "refused")
    let kept = try outside("a").filter { $0.hasPrefix("keep.md (kept by Ardia ") }
    XCTAssertEqual(kept.count, 1, "the user's file sits under a visible name, not a hidden temporary one")
    XCTAssertEqual(try String(contentsOfFile: "\(base)/outside-a/\(kept[0])", encoding: .utf8), "user data")
    XCTAssertTrue((reply["message"] as? String ?? "").contains(kept[0]), "the error names where it went")
    XCTAssertTrue(try outside("a").allSatisfy { !$0.hasPrefix(".") }, "nothing hidden is left")
  }

  func testAnOverwriteInAGrantKeepsTheFilesModeAndNeverWidensIt() throws {
    let grant = "\(base)/grant"
    try FileManager.default.createDirectory(atPath: grant, withIntermediateDirectories: true)
    let granted = PluginFileStore(root: grant, isData: false, identity: try identity(grant))
    XCTAssertEqual(write("private.md", "v1", on: granted)["ok"] as? Bool, true)
    XCTAssertEqual(chmod("\(grant)/private.md", 0o600), 0)
    var seen: [mode_t] = []
    PluginFileStore.mutationPoint = { label in
      guard label == "rename" else { return }
      for name in (try? FileManager.default.contentsOfDirectory(atPath: grant)) ?? [] where name.contains(".ardia-") {
        var info = stat()
        guard lstat("\(grant)/\(name)", &info) == 0 else { continue }
        XCTAssertEqual(info.st_mode & 0o7777, 0o700, "codex round 6: Ardia saves through a folder only it can use")
        if lstat("\(grant)/\(name)/\(PrivateStage.entry)", &info) == 0 { seen.append(info.st_mode & 0o7777) }
      }
    }
    XCTAssertEqual(write("private.md", "v2", on: granted)["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = nil
    var info = stat()
    XCTAssertEqual(stat("\(grant)/private.md", &info), 0)
    XCTAssertEqual(info.st_mode & 0o7777, 0o600, "the replacement has the file's own mode")
    XCTAssertEqual(seen, [0o600], "the temporary file is never wider than the file it replaces")
    XCTAssertEqual(write("new.md", "n", on: granted)["ok"] as? Bool, true)
    XCTAssertEqual(stat("\(grant)/new.md", &info), 0)
    XCTAssertEqual(info.st_mode & 0o7777, 0o644, "a new file in a grant gets the grant's usual mode")
  }

  func testAnAppendThatLandsAfterTheFolderMovedIsReportedNotTruncated() throws {
    XCTAssertEqual(write("a/log", "theirs")["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = moveOutAt("appended", "a")
    XCTAssertEqual(code(store.perform(["op": "append", "path": "a/log", "data": b64("+mine")])), "refused")
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(try String(contentsOfFile: "\(base)/outside-a/log", encoding: .utf8), "theirs+mine", "what was written stays; nothing is truncated")
  }

  func testAnOperationRevokedEndsOnlyThatOperationsCommits() throws {
    let access = PluginFileAccess()
    let stage = UUID().uuidString
    let gated = gatedStore(access, operation: stage)
    let staged = gated.perform(["op": "stage", "path": "x.zip", "stage": stage, "data": b64("part"), "first": true])
    XCTAssertEqual(staged["ok"] as? Bool, true)
    access.revoke(plugin: "p", root: PluginFileAccess.operationPrefix + stage)
    XCTAssertEqual(code(gated.perform(["op": "publish", "path": "x.zip", "stage": stage, "stageIdentity": ["device": staged["device"] as Any, "inode": staged["inode"] as Any]])), "refused")
    XCTAssertFalse(FileManager.default.fileExists(atPath: "\(root)/x.zip"))
    XCTAssertEqual(write("other.md", "x", on: gated)["ok"] as? Bool, false, "the same gate carries the operation")
    XCTAssertEqual(write("other.md", "x", on: gatedStore(access))["ok"] as? Bool, true, "other calls of the plugin go on")
  }

  func testAReadBoundToAFileRefusesAnotherFilePutAtItsName() throws {
    XCTAssertEqual(write("picked.zip", "one")["ok"] as? Bool, true)
    let first = store.perform(["op": "read", "path": "picked.zip", "offset": 0, "length": 0])
    let bound: [String: Any] = ["device": first["device"] as Any, "inode": first["inode"] as Any]
    XCTAssertEqual(store.perform(["op": "read", "path": "picked.zip", "fileIdentity": bound])["found"] as? Bool, true, "positive control")
    XCTAssertEqual(write("picked.zip", "two")["ok"] as? Bool, true)
    XCTAssertEqual(code(store.perform(["op": "read", "path": "picked.zip", "fileIdentity": bound])), "refused")
  }

  func testAFolderPutAtTheNameJustBeforeTheRenameIsLeftWholeAndOnlyArdiasTemporaryGoes() throws {
    XCTAssertEqual(write("doc.md", "old")["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = { label in
      guard label == "write" else { return }
      try? FileManager.default.removeItem(atPath: "\(self.root)/doc.md")
      try? FileManager.default.createDirectory(atPath: "\(self.root)/doc.md", withIntermediateDirectories: false)
      try? "user data".write(toFile: "\(self.root)/doc.md/inside.txt", atomically: false, encoding: .utf8)
    }
    XCTAssertEqual(code(write("doc.md", "new")), "refused")
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(try String(contentsOfFile: "\(root)/doc.md/inside.txt", encoding: .utf8), "user data")
    XCTAssertEqual(try FileManager.default.contentsOfDirectory(atPath: root).filter { $0.contains(".ardia-") }, [], "Ardia's temporary file is gone")
  }

  func testAFolderThatMovesRightAfterTheRenameKeepsWhatLandedAndNothingIsSwappedBack() throws {
    XCTAssertEqual(write("a/keep.md", "old")["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = moveOutAt("placed", "a")
    XCTAssertEqual(code(write("a/keep.md", "new")), "refused")
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(try outside("a"), ["keep.md"], "no temporary or backup left beside it")
    XCTAssertEqual(try String(contentsOfFile: "\(base)/outside-a/keep.md", encoding: .utf8), "new", "the moved folder's contents are left as they landed")
  }

  func testAnAppendNeverTruncatesAndOnlyUnlinksAFileItCreated() throws {
    XCTAssertEqual(write("a/log", "theirs")["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = moveOutAt("append", "a")
    XCTAssertEqual(code(store.perform(["op": "append", "path": "a/log", "data": b64("mine")])), "refused")
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(try String(contentsOfFile: "\(base)/outside-a/log", encoding: .utf8), "theirs")
    let source = try String(contentsOfFile: #filePath.replacingOccurrences(of: "plugin-tests/PluginFileHardeningTests.swift", with: "ios/PluginCore/PluginFileStore+Writing.swift"), encoding: .utf8)
      + (try String(contentsOfFile: #filePath.replacingOccurrences(of: "plugin-tests/PluginFileHardeningTests.swift", with: "ios/PluginCore/PluginFileStore+Staging.swift"), encoding: .utf8))
    XCTAssertFalse(source.contains("ftruncate"), "no rollback truncates a file")
  }

  func testRecursiveListSkipsAFolderMovedOutMidway() throws {
    XCTAssertEqual(write("a/b/secret.md", "k")["ok"] as? Bool, true)
    PluginFileStore.commitPoint = { label in if label == "list:a" { try? FileManager.default.moveItem(atPath: "\(self.root)/a", toPath: "\(self.base)/outside-a") } }
    let listed = (store.perform(["op": "list", "recursive": true])["entries"] as? [[String: Any]] ?? []).compactMap { $0["path"] as? String }
    XCTAssertFalse(listed.contains("a/b/secret.md"))
  }

  func testHardLinkedFilesAreRefused() throws {
    let outside = "\(base)/outside.txt"
    try "secret".write(toFile: outside, atomically: true, encoding: .utf8)
    XCTAssertEqual(link(outside, "\(root)/linked.txt"), 0)
    XCTAssertEqual(code(store.perform(["op": "read", "path": "linked.txt"])), "refused")
    XCTAssertEqual(code(store.perform(["op": "append", "path": "linked.txt", "data": b64("x")])), "refused")
    XCTAssertEqual(code(write("linked.txt", "x")), "refused")
    XCTAssertEqual(try String(contentsOfFile: outside, encoding: .utf8), "secret")
    XCTAssertEqual(store.perform(["op": "remove", "path": "linked.txt"])["removed"] as? Bool, true)
  }

  func testPathsDeeperThanTheListCapAreRefused() {
    let deepest = (1...PluginFileStore.maxDepth).map { "d\($0)" }.joined(separator: "/")
    XCTAssertEqual(write(deepest, "x")["ok"] as? Bool, true)
    XCTAssertEqual(code(write("\(deepest)/one-more", "x")), "bad_path")
    XCTAssertEqual(code(store.perform(["op": "read", "path": "\(deepest)/one-more"])), "bad_path")
  }

  func testRawPlaceholderNamesAreRefused() throws {
    let plist = try PropertyListSerialization.data(fromPropertyList: ["NSURLFileSizeKey": 3], format: .binary, options: 0)
    FileManager.default.createFile(atPath: "\(root)/.note.md.icloud", contents: plist)
    for op in ["read", "stat", "remove", "list"] {
      XCTAssertEqual(code(store.perform(["op": op, "path": ".note.md.icloud"])), "bad_path", op)
    }
    XCTAssertEqual(code(write("a/.x.icloud", "x")), "bad_path")
    XCTAssertEqual(code(write(".icloud", "x")), nil)
    XCTAssertTrue(FileManager.default.fileExists(atPath: "\(root)/.note.md.icloud"))
  }

  func testTicketsTakenBeforeARevokeGoStale() {
    let access = PluginFileAccess()
    let before = access.ticket()
    access.revoke(plugin: "notes", root: "/g")
    XCTAssertTrue(access.allows(before, plugin: "notes", root: nil))
    XCTAssertFalse(access.allows(before, plugin: "notes", root: "/g"))
    XCTAssertTrue(access.allows(before, plugin: "notes", root: "/h"))
    XCTAssertTrue(access.allows(access.ticket(), plugin: "notes", root: "/g"))
    let second = access.ticket()
    access.revoke(plugin: "notes", root: nil)
    XCTAssertFalse(access.allows(second, plugin: "notes", root: nil))
    XCTAssertFalse(access.allows(second, plugin: "notes", root: "/h"))
    XCTAssertTrue(access.allows(second, plugin: "other", root: nil))
    XCTAssertTrue(access.allows(access.ticket(), plugin: "notes", root: nil))
    XCTAssertFalse(access.allows(nil, plugin: "other", root: nil))
    XCTAssertFalse(access.allows(-1, plugin: "other", root: nil))
  }


  func shared(_ dir: String) throws -> [String] { try FileManager.default.contentsOfDirectory(atPath: dir).filter { $0.contains(".ardia-") || $0.contains("kept by Ardia") } }

  func testCodexRound6CleanupNeverDeletesAFileThatTookTheTemporaryName() throws {
    XCTAssertEqual(write("doc.md", "old")["ok"] as? Bool, true)
    var theirs: String?
    PluginFileStore.mutationPoint = { label in
      if label == "rename" { chmod("\(self.root)/doc.md", 0o640) }
      guard label == "unlink", theirs == nil else { return }
      for name in (try? FileManager.default.contentsOfDirectory(atPath: self.root)) ?? [] where name.hasPrefix(".doc.md.ardia-") {
        var info = stat()
        guard lstat("\(self.root)/\(name)", &info) == 0, (info.st_mode & S_IFMT) == S_IFREG else { continue }
        unlink("\(self.root)/\(name)")
        try? "theirs".write(toFile: "\(self.root)/\(name)", atomically: false, encoding: .utf8)
        theirs = name
      }
    }
    XCTAssertEqual(code(write("doc.md", "new")), "refused")
    PluginFileStore.mutationPoint = nil
    if let theirs { XCTAssertEqual(try? String(contentsOfFile: "\(root)/\(theirs)", encoding: .utf8), "theirs", "a file that took the temporary name is never deleted") }
    XCTAssertEqual(try String(contentsOfFile: "\(root)/doc.md", encoding: .utf8), "old")
    XCTAssertEqual(try shared(root).filter { $0 != theirs }, [], "Ardia leaves nothing of its own in the folder")
  }

  func testCodexRound6AFileWrittenDuringTheSwapBackIsNeitherHiddenNorReportedAsLeftAlone() throws {
    XCTAssertEqual(write("doc.md", "original")["ok"] as? Bool, true)
    PluginFileStore.mutationPoint = { label in
      if label == "publish" {
        try? FileManager.default.removeItem(atPath: "\(self.root)/doc.md")
        try? "competitor".write(toFile: "\(self.root)/doc.md", atomically: false, encoding: .utf8)
      }
      if label == "swapped" {
        try? FileManager.default.removeItem(atPath: "\(self.root)/doc.md")
        try? "newest".write(toFile: "\(self.root)/doc.md", atomically: false, encoding: .utf8)
      }
    }
    let reply = write("doc.md", "mine")
    PluginFileStore.mutationPoint = nil
    XCTAssertEqual(code(reply), "refused")
    let names = try FileManager.default.contentsOfDirectory(atPath: root)
    let texts = Dictionary(uniqueKeysWithValues: names.compactMap { name in (try? String(contentsOfFile: "\(root)/\(name)", encoding: .utf8)).map { (name, $0) } })
    XCTAssertTrue(texts.values.contains("newest"), "the newest file is still there: \(texts)")
    XCTAssertTrue(texts.values.contains("competitor"), "and so is the one swapped out: \(texts)")
    XCTAssertFalse(texts.values.contains("mine"), "Ardia's copy is gone")
    let message = reply["message"] as? String ?? ""
    for (name, text) in texts where name != "doc.md" && ["newest", "competitor"].contains(text) {
      XCTAssertFalse(name.hasPrefix("."), "a file Ardia moved aside is never hidden: \(name)")
      XCTAssertTrue(message.contains(name), "the answer says where it is: \(message)")
    }
    XCTAssertFalse(message.contains("left alone") && texts["doc.md"] != "newest", "it doesn't claim to have left alone what it moved: \(message)")
  }

  func testCodexRound6AReplacementKeepsSetuidAndSetgid() throws {
    XCTAssertEqual(write("tool", "v1")["ok"] as? Bool, true)
    XCTAssertEqual(chmod("\(root)/tool", 0o6755), 0)
    var info = stat()
    XCTAssertEqual(stat("\(root)/tool", &info), 0)
    guard info.st_mode & 0o7777 == 0o6755 else { throw XCTSkip("this volume doesn't keep setuid and setgid") }
    let reply = write("tool", "v2")
    XCTAssertEqual(stat("\(root)/tool", &info), 0)
    if reply["ok"] as? Bool == true {
      XCTAssertEqual(info.st_mode & 0o7777, 0o6755, "the replacement has the original's mode")
      XCTAssertEqual(try String(contentsOfFile: "\(root)/tool", encoding: .utf8), "v2")
    } else {
      XCTAssertEqual(code(reply), "refused", "a mode that can't be kept is refused, never dropped")
      XCTAssertEqual(try String(contentsOfFile: "\(root)/tool", encoding: .utf8), "v1")
      XCTAssertEqual(info.st_mode & 0o7777, 0o6755)
    }
    XCTAssertEqual(try shared(root), [])
  }
}
