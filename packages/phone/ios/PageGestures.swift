import ArdiaBrowser
import ArdiaDesign
import SwiftUI
import UIKit
import WebKit

@MainActor
final class PageGestures: NSObject, UIGestureRecognizerDelegate {
  enum Swipe: String {
    case anywhere
    case edges
    case off
  }

  private struct SwipeState {
    var direction: SwipeNavigationDirection
    var isPastHistory: Bool
    var targetItem: WKBackForwardListItem?
    var target: UIView
    var shade: UIView
    var isPastCommit = false
  }

  private struct SettlingSwipe {
    let token: Int
    let state: SwipeState
    let commit: Bool
    let origin: WebTab?
  }

  static let commitDistance = Layout.swipeCommit
  static let flickDistance = Layout.swipeFlickCommit
  static let commitHysteresis: CGFloat = 12
  static let parallax = -Layout.swipeParallax
  static let refreshDeadline: Duration = .seconds(8)
  static let edgeWidth: CGFloat = 24
  static let decideDistance: CGFloat = 10
  static let maxSettleVelocity: CGFloat = 6
  static let snapshotFade = 0.2
  static let snapshotHoldLimit: Duration = .milliseconds(600)
  static let firstPaintGrace: Duration = .milliseconds(50)

  var swipe: Swipe = .edges {
    didSet { if swipe != oldValue { apply() } }
  }

  var pulls = true {
    didSet { if pulls != oldValue { apply() } }
  }

  var closesPastBack = false {
    didSet { if closesPastBack != oldValue { apply() } }
  }

  var reopensPastForward = false {
    didSet { if reopensPastForward != oldValue { apply() } }
  }

  var onSwipedPastHistory: ((SwipeNavigationDirection) -> Void)?
  var ignoresTouch: ((UITouch) -> Bool)?

  var isSwiping: Bool { state != nil }

  private weak var container: UIView?
  private weak var webView: WKWebView?
  private weak var page: WebTab?
  private lazy var pan = UIPanGestureRecognizer(target: self, action: #selector(handleSwipe(_:)))
  private let refreshControl = UIRefreshControl()
  private var state: SwipeState?
  private var settling: SettlingSwipe?
  private var settlingToken = 0
  private var animator: UIViewPropertyAnimator?
  private var fadingTarget: UIView?
  private var awaitingDestinationCommit = false
  private var commitWatch: Task<Void, Never>? {
    didSet { oldValue?.cancel() }
  }
  private var chain = PageSwipeChain<ObjectIdentifier>()
  private var plannedDirection: SwipeNavigationDirection?
  private var refreshTimeout: Task<Void, Never>?
  private lazy var refreshFeedback = UIImpactFeedbackGenerator(style: .light, view: container ?? UIView())

  init(container: UIView) {
    self.container = container
    super.init()
    pan.delegate = self
    pan.maximumNumberOfTouches = 1
    container.addGestureRecognizer(pan)
    refreshControl.tintColor = UIColor(BrowsePalette.loadingBorder)
    refreshControl.addTarget(self, action: #selector(refreshPulled), for: .valueChanged)
  }

  func attach(_ webView: WKWebView?, page: WebTab?) {
    if webView !== self.webView {
      cancel()
      if let old = self.webView, old.scrollView.refreshControl === refreshControl { old.scrollView.refreshControl = nil }
    }
    self.webView = webView
    self.page = page
    apply()
  }

  func detach() {
    cancel()
    endRefreshing()
    if let webView, webView.scrollView.refreshControl === refreshControl { webView.scrollView.refreshControl = nil }
    webView = nil
    page = nil
  }

  func pageStoppedLoading(finishedLoad: Bool = false) {
    endRefreshing()
    if finishedLoad, page?.webView?.isLoading != true {
      chain.pending = nil
    }
  }

  private func apply() {
    guard let webView else { return }
    webView.allowsBackForwardNavigationGestures = swipe == .edges
    pan.isEnabled = swipe == .anywhere || swipe == .edges && (closesPastBack || reopensPastForward)
    if pulls {
      if webView.scrollView.refreshControl !== refreshControl { webView.scrollView.refreshControl = refreshControl }
    } else if webView.scrollView.refreshControl === refreshControl {
      endRefreshing()
      webView.scrollView.refreshControl = nil
    }
  }

  private func endRefreshing() {
    refreshTimeout?.cancel()
    refreshTimeout = nil
    if refreshControl.isRefreshing { refreshControl.endRefreshing() }
  }

  @objc private func refreshPulled() {
    guard let page else { return endRefreshing() }
    refreshFeedback.impactOccurred()
    page.reload()
    refreshTimeout?.cancel()
    refreshTimeout = Task { @MainActor [weak self] in
      try? await Task.sleep(for: Self.refreshDeadline)
      guard !Task.isCancelled else { return }
      self?.endRefreshing()
    }
  }

  func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
    ignoresTouch?(touch) != true
  }

  func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
    guard recognizer === pan, let page else { return false }
    guard let direction = acceptedSwipeDirection(on: page) else { return false }
    plannedDirection = direction
    if isSettling {
      if !page.isPrivate { PendingCounts.add(PendingCounts.pageSwipesOverlapped) }
      settleNow()
    }
    return true
  }

  private func settleNow() {
    if let animator {
      animator.stopAnimation(true)
      self.animator = nil
    }
    if let settling {
      completeSettle(token: settling.token, keepSnapshot: false)
    } else if let state {
      clearSwipeViews(state)
      self.state = nil
      chain.settling = nil
    }
    clearFadingTarget()
  }

  private var isSettling: Bool { animator != nil || settling != nil || state != nil || fadingTarget != nil }

  private func acceptedSwipeDirection(on page: WebTab) -> SwipeNavigationDirection? {
    guard swipe != .off, let container, let webView, webView.superview === container else { return nil }
    guard let direction = PageSwipeChain<ObjectIdentifier>.direction(
      translation: pan.translation(in: container),
      velocity: pan.velocity(in: container),
      decideDistance: Self.decideDistance
    ) else { return nil }
    let back = direction == .back
    let resolved = evaluateHistory(for: direction, on: page, in: webView)
    if swipe == .edges {
      guard case .pastHistory = resolved.availability else { return nil }
      let startX = pan.location(in: container).x - pan.translation(in: container).x
      return (back ? startX <= Self.edgeWidth : startX >= container.bounds.width - Self.edgeWidth) ? direction : nil
    }
    if case .blocked = resolved.availability { return nil }
    let leavingCurrentPage = settling?.commit == true || awaitingDestinationCommit
    if !leavingCurrentPage {
      let point = untransformedLocation(in: webView, container: container)
      if Self.scrollerUnder(point, in: webView, canScrollBack: back) { return nil }
    }
    return direction
  }

  private func untransformedLocation(in webView: WKWebView, container: UIView) -> CGPoint {
    if webView.transform.isIdentity { return pan.location(in: webView) }
    let location = pan.location(in: container)
    let originX = webView.center.x - webView.bounds.width * webView.layer.anchorPoint.x
    let originY = webView.center.y - webView.bounds.height * webView.layer.anchorPoint.y
    return CGPoint(x: location.x - originX, y: location.y - originY)
  }

  private func historyItems(in webView: WKWebView) -> (items: [WKBackForwardListItem], ids: [ObjectIdentifier], currentIndex: Int) {
    let list = webView.backForwardList
    guard let current = list.currentItem else { return ([], [], -1) }
    let items = list.backList + [current] + list.forwardList
    return (items, items.map(ObjectIdentifier.init), list.backList.count)
  }

  private func evaluateHistory(
    for direction: SwipeNavigationDirection,
    on page: WebTab,
    in webView: WKWebView
  ) -> (availability: PageSwipeChain<ObjectIdentifier>.Availability, targetItem: WKBackForwardListItem?) {
    if page.failure != nil { chain.pending = nil }
    let snapshot = historyItems(in: webView)
    let availability = chain.availability(
      for: direction,
      items: snapshot.ids,
      currentIndex: snapshot.currentIndex,
      fallbackCanGoBack: page.canGoBack,
      fallbackCanGoForward: page.canGoForward,
      closesPastBack: closesPastBack,
      reopensPastForward: reopensPastForward,
      committedDocuments: page.committedDocuments,
      sameDocumentNavigations: page.sameDocumentNavigations
    )
    let targetItem: WKBackForwardListItem?
    if case .history(let index, _) = availability, snapshot.items.indices.contains(index) {
      targetItem = snapshot.items[index]
    } else {
      targetItem = nil
    }
    return (availability, targetItem)
  }

  static func scrollerUnder(_ point: CGPoint, in webView: WKWebView, canScrollBack back: Bool) -> Bool {
    var view = webView.hitTest(point, with: nil)
    while let current = view, current !== webView {
      if let scroller = current as? UIScrollView, scroller.isScrollEnabled, canScroll(scroller, back: back) { return true }
      view = current.superview
    }
    return canScroll(webView.scrollView, back: back)
  }

  static func canScroll(_ scroller: UIScrollView, back: Bool) -> Bool {
    let inset = scroller.adjustedContentInset
    guard scroller.contentSize.width > scroller.bounds.width - inset.left - inset.right + 1 else { return false }
    if back { return scroller.contentOffset.x > -inset.left + 1 }
    return scroller.contentOffset.x + scroller.bounds.width < scroller.contentSize.width + inset.right - 1
  }

  @objc private func handleSwipe(_ recognizer: UIPanGestureRecognizer) {
    guard let container, let webView, let page else { return }
    let width = container.bounds.width
    switch recognizer.state {
    case .began:
      let direction = plannedDirection ?? PageSwipeChain<ObjectIdentifier>.direction(
        translation: recognizer.translation(in: container),
        velocity: recognizer.velocity(in: container),
        decideDistance: Self.decideDistance
      ) ?? (recognizer.velocity(in: container).x > 0 ? .back : .forward)
      plannedDirection = nil
      let resolved = evaluateHistory(for: direction, on: page, in: webView)
      if case .blocked = resolved.availability { return }
      let isPastHistory: Bool
      if case .pastHistory = resolved.availability {
        isPastHistory = true
      } else {
        isPastHistory = false
      }
      let targetItem = resolved.targetItem
      let scrollPan = webView.scrollView.panGestureRecognizer
      scrollPan.isEnabled = false
      scrollPan.isEnabled = true
      let snapshotImage: UIImage?
      if isPastHistory {
        snapshotImage = nil
      } else if let targetItem {
        snapshotImage = page.snapshotForSwipe(to: targetItem)
      } else {
        snapshotImage = page.snapshotForSwipe(direction)
      }
      let target: UIView
      if let image = snapshotImage {
        let imageView = UIImageView(image: image)
        imageView.contentMode = .scaleAspectFill
        imageView.clipsToBounds = true
        target = imageView
      } else {
        target = UIView()
      }
      let pageFrame = CGRect(x: webView.center.x - webView.bounds.width * webView.layer.anchorPoint.x, y: webView.center.y - webView.bounds.height * webView.layer.anchorPoint.y, width: webView.bounds.width, height: webView.bounds.height)
      target.backgroundColor = webView.underPageBackgroundColor ?? .systemBackground
      target.frame = pageFrame
      target.isUserInteractionEnabled = false
      let shade = UIView(frame: pageFrame)
      shade.backgroundColor = UIColor.black.withAlphaComponent(0.12)
      shade.isUserInteractionEnabled = false
      if direction == .back {
        container.insertSubview(target, belowSubview: webView)
        container.insertSubview(shade, aboveSubview: target)
        target.transform = CGAffineTransform(translationX: -width * Self.parallax, y: 0)
      } else {
        container.insertSubview(target, aboveSubview: webView)
        target.transform = CGAffineTransform(translationX: width, y: 0)
        target.layer.shadowColor = UIColor.black.cgColor
        target.layer.shadowOpacity = 0.18
        target.layer.shadowRadius = 12
        target.layer.shadowPath = UIBezierPath(rect: target.bounds).cgPath
        container.insertSubview(shade, belowSubview: target)
      }
      webView.layer.shadowColor = UIColor.black.cgColor
      webView.layer.shadowOpacity = direction == .back ? 0.18 : 0
      webView.layer.shadowRadius = 12
      webView.layer.shadowPath = UIBezierPath(rect: webView.bounds).cgPath
      state = SwipeState(direction: direction, isPastHistory: isPastHistory, targetItem: targetItem, target: target, shade: shade)
    case .changed:
      guard var state else { return }
      let raw = recognizer.translation(in: container).x
      layout(state, progress: progress(raw, state.direction))
      let signed = state.direction == .back ? raw : -raw
      let isPastCommit = state.isPastCommit ? signed > Self.commitDistance - Self.commitHysteresis : signed > Self.commitDistance
      if isPastCommit != state.isPastCommit {
        state.isPastCommit = isPastCommit
        self.state = state
      }
    case .ended, .cancelled, .failed:
      plannedDirection = nil
      guard let state else { return }
      let raw = recognizer.translation(in: container).x
      let velocity = recognizer.velocity(in: container).x
      let commits = PageSwipeChain<ObjectIdentifier>.shouldCommit(
        translation: raw,
        velocity: velocity,
        direction: state.direction,
        ended: recognizer.state == .ended,
        commitDistance: Self.commitDistance,
        flickDistance: Self.flickDistance
      )
      finish(state, commit: commits, velocity: abs(velocity), progress: progress(raw, state.direction))
    default:
      break
    }
  }

  private func progress(_ translation: CGFloat, _ direction: SwipeNavigationDirection) -> CGFloat {
    let signed = direction == .back ? translation : -translation
    return min(max(signed / max(container?.bounds.width ?? 1, 1), 0), 1)
  }

  private func layout(_ state: SwipeState, progress: CGFloat) {
    guard let webView, let width = container?.bounds.width else { return }
    switch state.direction {
    case .back:
      webView.transform = CGAffineTransform(translationX: width * progress, y: 0)
      state.target.transform = CGAffineTransform(translationX: -width * Self.parallax * (1 - progress), y: 0)
      state.shade.alpha = 1 - progress
    case .forward:
      state.target.transform = CGAffineTransform(translationX: width * (1 - progress), y: 0)
      webView.transform = CGAffineTransform(translationX: -width * Self.parallax * progress, y: 0)
      state.shade.alpha = progress
    }
  }

  private func finish(_ state: SwipeState, commit: Bool, velocity: CGFloat, progress: CGFloat) {
    let initial = PageSwipeChain<ObjectIdentifier>.settleInitialVelocity(
      velocity: velocity,
      progress: progress,
      width: container?.bounds.width ?? 1,
      commit: commit,
      maxVelocity: Self.maxSettleVelocity
    )
    let animator = UIViewPropertyAnimator(duration: 0.22, timingParameters: UISpringTimingParameters(dampingRatio: 1, initialVelocity: CGVector(dx: initial, dy: 0)))
    animator.addAnimations { [self] in layout(state, progress: commit ? 1 : 0) }
    settlingToken += 1
    let token = settlingToken
    settling = SettlingSwipe(token: token, state: state, commit: commit, origin: page)
    chain.settling = commit ? .init(direction: state.direction, isPastHistory: state.isPastHistory, target: state.targetItem.map(ObjectIdentifier.init)) : nil
    animator.addCompletion { [weak self] _ in
      self?.completeSettle(token: token, keepSnapshot: true)
    }
    self.animator = animator
    animator.startAnimation()
  }

  private func completeSettle(token: Int, keepSnapshot: Bool) {
    guard let settling, settling.token == token else { return }
    self.settling = nil
    chain.settling = nil
    animator = nil
    let swipeState = settling.state
    if state?.target === swipeState.target { state = nil }
    clearWebViewTransformAndShadow()
    swipeState.shade.removeFromSuperview()
    guard settling.commit, let page = settling.origin, page === self.page, let container else {
      swipeState.target.removeFromSuperview()
      if !awaitingDestinationCommit, self.page?.webView?.isLoading != true {
        chain.pending = nil
      }
      return
    }
    let committed = page.committedDocuments
    let sameDoc = page.sameDocumentNavigations
    if keepSnapshot {
      container.bringSubviewToFront(swipeState.target)
      swipeState.target.transform = .identity
      swipeState.target.layer.shadowOpacity = 0
      swipeState.target.layer.shadowRadius = 0
      swipeState.target.layer.shadowPath = nil
      swipeState.target.layer.shadowColor = nil
      fadingTarget = swipeState.target
    } else {
      swipeState.target.removeFromSuperview()
    }
    let waitsForLoad = performCommittedNavigation(for: swipeState, on: page, committed: committed, sameDoc: sameDoc)
    if keepSnapshot {
      fadeWhenDrawn(swipeState.target, page: page, committed: committed, sameDoc: sameDoc, waitsForLoad: waitsForLoad)
    }
  }

  private func performCommittedNavigation(
    for swipeState: SwipeState,
    on page: WebTab,
    committed: Int,
    sameDoc: Int
  ) -> Bool {
    if swipeState.isPastHistory {
      let allowed = swipeState.direction == .back ? closesPastBack : reopensPastForward
      if allowed { onSwipedPastHistory?(swipeState.direction) }
      return false
    }
    if let targetItem = swipeState.targetItem, let webView = page.webView, let currentItem = webView.backForwardList.currentItem {
      let list = webView.backForwardList
      let adjacent = swipeState.direction == .back ? list.backItem : list.forwardItem
      if targetItem === currentItem {
        if chain.pending?.from == ObjectIdentifier(currentItem) {
          _ = page.goToHistoryItem(targetItem)
        }
        chain.pending = nil
        return false
      }
      if targetItem !== adjacent {
        let inDirection = swipeState.direction == .back
          ? list.backList.contains { $0 === targetItem }
          : list.forwardList.contains { $0 === targetItem }
        if inDirection {
          let navigated = page.goToHistoryItem(targetItem)
          if navigated, webView.backForwardList.currentItem === currentItem {
            chain.recordNavigation(
              to: ObjectIdentifier(targetItem),
              from: ObjectIdentifier(currentItem),
              committedDocuments: committed,
              sameDocumentNavigations: sameDoc
            )
          } else {
            chain.pending = nil
          }
          return navigated
        }
      }
    }
    let canStep = swipeState.direction == .back ? page.canGoBack : page.canGoForward
    if canStep {
      let priorCurrent = page.webView?.backForwardList.currentItem
      let expectedTarget = swipeState.direction == .back
        ? page.webView?.backForwardList.backItem
        : page.webView?.backForwardList.forwardItem
      let navigated = swipeState.direction == .back ? page.goBack() : page.goForward()
      if navigated,
         let priorCurrent,
         let expectedTarget,
         page.webView?.backForwardList.currentItem === priorCurrent {
        chain.recordNavigation(
          to: ObjectIdentifier(expectedTarget),
          from: ObjectIdentifier(priorCurrent),
          committedDocuments: committed,
          sameDocumentNavigations: sameDoc
        )
      } else {
        chain.pending = nil
      }
      return navigated
    }
    return false
  }

  private func fadeWhenDrawn(
    _ target: UIView,
    page: WebTab,
    committed: Int,
    sameDoc: Int,
    waitsForLoad: Bool
  ) {
    let fade = { [weak self, weak target, weak page] in
      guard let self, let target, self.fadingTarget === target else { return }
      self.commitWatch = nil
      self.awaitingDestinationCommit = false
      UIView.animate(withDuration: Self.snapshotFade, delay: 0, options: [.curveEaseOut, .allowUserInteraction]) {
        target.alpha = 0
      } completion: { [weak self] _ in
        target.removeFromSuperview()
        if self?.fadingTarget === target {
          self?.fadingTarget = nil
          if page?.webView?.isLoading != true { self?.chain.pending = nil }
        }
      }
    }
    guard waitsForLoad else {
      awaitingDestinationCommit = false
      fade()
      return
    }
    awaitingDestinationCommit = true
    commitWatch = Task { @MainActor [weak self, weak page] in
      let deadline = ContinuousClock.now + Self.snapshotHoldLimit
      while ContinuousClock.now < deadline, !Task.isCancelled, let page,
            page.committedDocuments == committed,
            page.sameDocumentNavigations == sameDoc {
        try? await Task.sleep(for: .milliseconds(16))
      }
      guard !Task.isCancelled else { return }
      self?.awaitingDestinationCommit = false
      if page?.webView?.isLoading != true { self?.chain.pending = nil }
      let grace = PageSwipeChain<ObjectIdentifier>.paintGrace(
        remaining: ContinuousClock.now.duration(to: deadline),
        firstPaintGrace: Self.firstPaintGrace
      )
      if grace > .zero {
        try? await Task.sleep(for: grace)
        guard !Task.isCancelled else { return }
      }
      fade()
    }
  }

  private func clearWebViewTransformAndShadow() {
    webView?.transform = .identity
    webView?.layer.shadowOpacity = 0
    webView?.layer.shadowRadius = 0
    webView?.layer.shadowPath = nil
    webView?.layer.shadowColor = nil
  }

  private func clearSwipeViews(_ state: SwipeState) {
    state.target.removeFromSuperview()
    state.shade.removeFromSuperview()
    clearWebViewTransformAndShadow()
  }

  private func clearFadingTarget() {
    let hadCover = fadingTarget != nil
    commitWatch = nil
    awaitingDestinationCommit = false
    fadingTarget?.layer.removeAllAnimations()
    fadingTarget?.removeFromSuperview()
    fadingTarget = nil
    if hadCover, page?.webView?.isLoading != true {
      chain.pending = nil
    }
  }

  func cancel() {
    animator?.stopAnimation(true)
    animator = nil
    settling = nil
    plannedDirection = nil
    chain.reset()
    clearFadingTarget()
    guard let state else { return }
    clearSwipeViews(state)
    self.state = nil
  }
}
