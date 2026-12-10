import ArdiaDesign
import ArdiaShell
import CoreGraphics
import Foundation
import Observation

@Observable
public final class DeckModel {
  public let source: any DeckSource
  @ObservationIgnored public let app: AppModel
  public let scroll: DeckAnimator
  public let spaceShift: DeckAnimator
  public private(set) var snapshot: DeckSnapshot
  public private(set) var tabs: [DeckTab] = []
  public private(set) var side: DeckSide = .normal
  public private(set) var query = ""
  public var layout: DeckLayoutMode
  public var confirmation: DeckConfirmation?
  public private(set) var liftedID: String?
  public private(set) var flying: DeckFlying?
  public let liftOffset: DeckAnimator
  public private(set) var isSpacePaging = false
  public private(set) var aimedSpaceIndex: Int?
  public private(set) var gridSelectionAnchor: String?
  @ObservationIgnored private var savedScroll: [DeckSide: CGFloat] = [:]
  @ObservationIgnored private var lastFocusedID: String?

  public init(source: any DeckSource, app: AppModel, layout: DeckLayoutMode = .stack, now: @escaping () -> Double = { MediaClock.now() }) {
    self.source = source
    self.app = app
    self.layout = layout
    scroll = DeckAnimator(scale: 1, now: now)
    spaceShift = DeckAnimator(scale: 100, now: now)
    liftOffset = DeckAnimator(0, scale: 100, now: now)
    snapshot = source.snapshot
    tabs = filtered()
  }

  public var isSearching: Bool { !query.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }

  public var focusedIndex: Int { DeckGeometry.focusedIndex(scroll: CGFloat(scroll.value), count: tabs.count) }

  public var focusedTab: DeckTab? { tabs.indices.contains(focusedIndex) ? tabs[focusedIndex] : nil }

  public var sideTabCount: Int { snapshot.tabs(on: side).count }

  public var canPageSpaces: Bool {
    snapshot.spaces.count > 1 && side == .normal && !isSearching
  }

  public var hasIncognitoTabs: Bool { snapshot.privateCount > 0 }

  public func refresh() {
    let wasIDs = tabs.map(\.id)
    snapshot = source.snapshot
    let next = filtered()
    tabs = next
    let nextIDs = next.map(\.id)
    if wasIDs != nextIDs, !isSearching {
      let target = DeckGeometry.scrollAfterChange(was: wasIDs, next: nextIDs, scroll: CGFloat(scroll.target))
      if scroll.isAnimating {
        scroll.animate(to: Double(target), token: Motion.settle)
      } else {
        scroll.set(Double(target))
      }
    }
    if let liftedID, !nextIDs.contains(liftedID) {
      self.liftedID = nil
      liftOffset.set(0)
    }
  }

  private func settleAfterRemoval(was: [String], wasScroll: CGFloat) {
    let target = scroll.target
    guard tabs.indices.contains(Int(target)) else { return }
    let anchor = tabs[Int(target)].id
    guard let oldIndex = was.firstIndex(of: anchor) else { return }
    let start = wasScroll - CGFloat(oldIndex) + CGFloat(target)
    guard abs(start - CGFloat(target)) > 0.001 else { return }
    scroll.set(Double(start))
    scroll.animate(to: target, token: Motion.settle)
  }

  private func filtered() -> [DeckTab] {
    snapshot.tabs(on: side).filter { $0.matches(query) }
  }

  public func enter(focusing selectedID: String?) {
    refresh()
    let ids = tabs.map(\.id)
    let position: CGFloat
    if let selectedID, let index = ids.firstIndex(of: selectedID) {
      if let tab = snapshot.tabs.first(where: { $0.id == selectedID }), tab.isPrivate != side.isIncognito {
        switchSide(to: tab.isPrivate ? .incognito : .normal, animated: false)
        enter(focusing: selectedID)
        return
      }
      position = CGFloat(index)
    } else if let selectedID, let tab = snapshot.tabs.first(where: { $0.id == selectedID }), tab.isPrivate != side.isIncognito {
      switchSide(to: tab.isPrivate ? .incognito : .normal, animated: false)
      enter(focusing: selectedID)
      return
    } else {
      position = DeckGeometry.initialScroll(count: ids.count)
    }
    scroll.set(Double(position))
    gridSelectionAnchor = selectedID
  }

  public func setQuery(_ text: String) {
    guard text != query else { return }
    query = text
    snapshot = source.snapshot
    tabs = filtered()
    scroll.set(Double(max(tabs.count - 1, 0)))
  }

  public func switchSide(to next: DeckSide? = nil, animated: Bool = true) {
    let target = next ?? side.toggled
    guard target != side else { return }
    savedScroll[side] = CGFloat(scroll.target)
    side = target
    query = ""
    snapshot = source.snapshot
    tabs = filtered()
    let restored = savedScroll[target] ?? DeckGeometry.initialScroll(count: tabs.count)
    scroll.set(Double(min(max(restored, 0), CGFloat(max(tabs.count - 1, 0)))))
  }

  @discardableResult
  public func open(_ tab: DeckTab) -> Bool {
    guard source.perform(.select(id: tab.id)) else { return false }
    lastFocusedID = tab.id
    return true
  }

  public var lifted: DeckLift? {
    liftedID.map { DeckLift(id: $0, offset: CGFloat(liftOffset.value)) }
  }

  public func beginLift(_ id: String) {
    if flying != nil {
      liftOffset.stop()
      flying = nil
    }
    liftedID = id
    liftOffset.set(0)
  }

  public func updateLift(_ dy: CGFloat) {
    guard liftedID != nil else { return }
    liftOffset.set(Double(DeckGeometry.lift(dy)))
  }

  public func endLift(dy: CGFloat, velocity: CGFloat, geometry: DeckGeometry, reduceMotion: Bool) {
    guard let id = liftedID else { return }
    let lift = DeckGeometry.lift(dy)
    guard DeckGeometry.shouldClose(translation: lift, velocity: velocity, cardHeight: geometry.cardHeight) else {
      liftOffset.animate(to: 0, velocity: Double(velocity), token: Motion.settle) { [weak self] in
        if self?.liftedID == id { self?.liftedID = nil }
      }
      return
    }
    app.haptics.play(.land)
    liftedID = nil
    guard !reduceMotion, let index = tabs.firstIndex(where: { $0.id == id }) else {
      liftOffset.set(0)
      close(id)
      return
    }
    flying = DeckFlying(tab: tabs[index], relative: CGFloat(index) - CGFloat(scroll.value))
    close(id, settling: true)
    liftOffset.animate(to: Double(geometry.flyAway), velocity: Double(velocity), token: Motion.cardFlyAway) { [weak self] in
      self?.flying = nil
      self?.liftOffset.set(0)
    }
  }

  public func close(_ id: String) {
    close(id, settling: false)
  }

  private func close(_ id: String, settling: Bool) {
    let wasFocused = focusedTab?.id
    let wasIDs = tabs.map(\.id)
    let wasScroll = CGFloat(scroll.value)
    let isPrivate = snapshot.tabs.first { $0.id == id }?.isPrivate ?? false
    guard source.perform(.close(ids: [id])) else { return }
    refresh()
    if settling { settleAfterRemoval(was: wasIDs, wasScroll: wasScroll) }
    if !isPrivate { offerUndo(count: 1, refocus: wasFocused) }
  }

  public func requestCloseAll() {
    let normal = snapshot.tabs(on: .normal).count
    let privates = snapshot.privateCount
    guard normal + privates > 0 else {
      app.toasts.show(.noOpenTabs())
      return
    }
    if privates > 0 {
      confirmation = .closeAll(count: normal + privates)
    } else {
      closeAll()
    }
  }

  public func requestCloseIncognito() {
    guard hasIncognitoTabs else { return }
    confirmation = .closeIncognito
  }

  public func confirm(_ confirmation: DeckConfirmation) {
    self.confirmation = nil
    switch confirmation {
    case .closeAll:
      closeAll()
    case .closeIncognito:
      guard source.perform(.closeAllPrivate) else { return }
      app.haptics.play(.lift)
      refresh()
    }
  }

  private func closeAll() {
    let wasFocused = focusedTab?.id
    let normal = snapshot.tabs(on: .normal).count
    guard source.perform(.closeAll) else { return }
    refresh()
    if normal > 0, snapshot.canReopen {
      offerUndo(count: source.lastClosedCount(), refocus: wasFocused)
    }
  }

  private func offerUndo(count: Int, refocus: String?) {
    let toast = Toast(
      key: "deckClosed",
      title: DeckCopy.closedTabs(count),
      systemImage: "checkmark",
      action: Toast.Action(title: DeckCopy.undo) { [weak self] in self?.undoClose(refocus: refocus) }
    )
    app.toasts.show(toast)
  }

  public func undoClose(refocus: String?) {
    let before = Set(snapshot.tabs.map(\.id))
    guard source.perform(.reopenLastClosed) else { return }
    if app.shell.surface != .deck { app.send(.openDeck) }
    if side.isIncognito { switchSide(to: .normal, animated: false) }
    refresh()
    let fresh = tabs.map(\.id).filter { !before.contains($0) }
    let resolved = refocus.map(source.currentID(for:))
    let target = resolved.flatMap { id in tabs.contains { $0.id == id } ? id : nil } ?? fresh.first
    if let target, let index = tabs.firstIndex(where: { $0.id == target }) {
      scroll.set(Double(index))
    }
  }

  public func moveToSpace(_ tab: DeckTab, to space: DeckSpace) {
    let from = tab.spaceId ?? snapshot.currentSpace?.id
    guard let from, from != space.id, source.perform(.moveToSpace(id: tab.id, spaceId: space.id)) else { return }
    app.haptics.play(.land)
    refresh()
    app.toasts.show(Toast(
      key: "deckMoved:" + tab.id,
      title: DeckCopy.movedToSpace(space.name),
      systemImage: "checkmark",
      action: Toast.Action(title: DeckCopy.undo) { [weak self] in self?.undoMove(tabID: tab.id, back: from) }
    ))
  }

  public func undoMove(tabID: String, back spaceId: String) {
    guard source.perform(.moveToSpace(id: tabID, spaceId: spaceId)) else { return }
    refresh()
    if let index = tabs.firstIndex(where: { $0.id == tabID }) {
      scroll.animate(to: Double(index), token: Motion.settle)
    }
  }

  public func move(_ id: String, before: String?) -> Bool {
    guard !isSearching, side == .normal, source.perform(.move(id: id, before: before)) else { return false }
    refresh()
    return true
  }

  public func selectSpace(_ space: DeckSpace) {
    guard space.id != snapshot.currentSpace?.id else { return }
    savedScroll[.normal] = nil
    guard source.perform(.selectSpace(id: space.id)) else { return }
    app.spaceLook = space.look
    app.haptics.play(.detent)
    snapshot = source.snapshot
    tabs = filtered()
    scroll.set(Double(DeckGeometry.initialScroll(count: tabs.count)))
  }

  public func tabs(inSpaceAt index: Int) -> [DeckTab] {
    guard snapshot.spaces.indices.contains(index) else { return [] }
    return snapshot.tabs(on: .normal, space: snapshot.spaces[index].id)
  }

  public func beginSpacePaging() {
    guard canPageSpaces else { return }
    spaceShift.stop()
    isSpacePaging = true
    aimedSpaceIndex = snapshot.currentSpaceIndex
  }

  public func updateSpacePaging(dx: CGFloat, width: CGFloat) {
    guard isSpacePaging else { return }
    let index = snapshot.currentSpaceIndex
    let count = snapshot.spaces.count
    spaceShift.set(Double(SpacePaging.offset(dx: dx, index: index, count: count, width: width)))
    let aimed = SpacePaging.aimed(dx: dx, index: index, count: count, width: width)
    if aimed != aimedSpaceIndex {
      aimedSpaceIndex = aimed
      app.haptics.play(.detent)
    }
  }

  public func endSpacePaging(dx: CGFloat, velocity: CGFloat, width: CGFloat, reduceMotion: Bool) {
    guard isSpacePaging else { return }
    let index = snapshot.currentSpaceIndex
    let count = snapshot.spaces.count
    let target = SpacePaging.target(dx: dx, velocity: velocity, index: index, count: count, width: width)
    aimedSpaceIndex = nil
    guard target != index else {
      spaceShift.animate(to: 0, velocity: Double(velocity), token: SpringToken(response: 0.35, damping: 1)) { [weak self] in
        self?.isSpacePaging = false
      }
      return
    }
    let space = snapshot.spaces[target]
    let outgoing: Double = target > index ? -Double(width) : Double(width)
    if reduceMotion {
      selectSpace(space)
      spaceShift.set(0)
      isSpacePaging = false
      return
    }
    spaceShift.animate(to: outgoing, velocity: Double(velocity), token: SpringToken(response: 0.26, damping: 1)) { [weak self] in
      guard let self else { return }
      self.selectSpace(space)
      self.spaceShift.set(-outgoing * 0.25)
      self.spaceShift.animate(to: 0, token: SpringToken(response: 0.35, damping: 1)) { [weak self] in
        self?.isSpacePaging = false
      }
    }
  }

  public func cancelSpacePaging() {
    aimedSpaceIndex = nil
    spaceShift.animate(to: 0, token: SpringToken(response: 0.35, damping: 1)) { [weak self] in
      self?.isSpacePaging = false
    }
  }
}
