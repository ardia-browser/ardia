import ArdiaDesign
import CoreGraphics
import Observation

@Observable
public final class DeckPullTransition: DeckTransition {
  public private(set) var phase: DeckTransitionPhase = .idle
  public private(set) var pose: DeckTransitionPose?
  let animator = SpringAnimator(0, scale: 0.01)
  @ObservationIgnored private var target: DeckPull.Target?
  @ObservationIgnored private var basePose: DeckTransitionPose?
  @ObservationIgnored var cardFrameFor: (String) -> CGRect? = { _ in nil }
  @ObservationIgnored var screen: CGSize = .zero
  @ObservationIgnored var screenCorner: CGFloat = 0
  @ObservationIgnored var reduceMotion = false

  public init() {}

  public var progress: CGFloat { CGFloat(animator.value) }

  public var tabID: String? {
    switch phase {
    case .idle: nil
    case .pulling(let id), .landingInDeck(let id), .returningToPage(let id), .openingCard(let id): id
    }
  }

  public func beginPull(tabID: String, pageFrame: CGRect, pageCorner: CGFloat) {
    animator.set(0)
    let screenSize = screen == .zero ? pageFrame.size : screen
    let card = cardFrameFor(tabID) ?? fallbackCard(in: screenSize)
    let scale = pageFrame.width > 0 ? card.width / pageFrame.width : 1
    let target = DeckPull.Target(screen: screenSize, card: card, corner: DeckGeometry.Arc.cardCorner * scale, screenCorner: pageCorner)
    self.target = target
    let pose = DeckTransitionPose(pageFrame: pageFrame, cardFrame: card, pageCorner: pageCorner, cardCorner: target.corner)
    basePose = pose
    self.pose = pose
    phase = .pulling(tabID: tabID)
  }

  public func updatePull(travel: CGFloat, velocity: CGFloat) {
    guard case .pulling = phase, let target, let basePose else { return }
    let shrink = DeckPull.shrink(travel: travel, pull: target.pull)
    let rise = DeckPull.rise(shrink: shrink, reach: target.reach)
    pose = DeckTransitionPose(
      pageFrame: basePose.pageFrame,
      cardFrame: basePose.cardFrame.offsetBy(dx: 0, dy: -rise),
      pageCorner: basePose.pageCorner,
      cardCorner: basePose.cardCorner
    )
    animator.set(Double(min(shrink, 1)))
  }

  @discardableResult
  public func endPull(travel: CGFloat, velocity: CGFloat) -> DeckTransitionOutcome {
    guard case .pulling(let id) = phase, let target else { return .page }
    let lands = DeckPull.lands(travel: travel, velocityY: velocity)
    pose = basePose
    let speed = Double(DeckPull.speed(velocityY: velocity, pull: target.pull))
    if lands {
      phase = .landingInDeck(tabID: id)
      if reduceMotion {
        animator.ease(to: 1, duration: Motion.fadeDuration) { [weak self] in self?.finish() }
      } else {
        animator.animate(to: 1, velocity: Motion.handoff.landingVelocity(speed, from: animator.presented, to: 1), token: Motion.handoff) { [weak self] in self?.finish() }
      }
      return .deck
    }
    phase = .returningToPage(tabID: id)
    animator.animate(to: 0, velocity: speed, token: Motion.handoff) { [weak self] in self?.finish() }
    return .page
  }

  public func hurryLanding() {
    guard case .landingInDeck = phase else { return }
    animator.animate(to: 1, token: SpringToken(response: DeckPull.hurryResponse, damping: 1)) { [weak self] in self?.finish() }
  }

  public func cancelPull() {
    guard case .pulling(let id) = phase else { return }
    phase = .returningToPage(tabID: id)
    pose = basePose
    animator.animate(to: 0, token: Motion.handoff) { [weak self] in self?.finish() }
  }

  public func openCard(tabID: String, cardFrame: CGRect, cardCorner: CGFloat) {
    openCard(tabID: tabID, cardFrame: cardFrame, cardCorner: cardCorner, completion: nil)
  }

  public func openCard(tabID: String, cardFrame: CGRect, cardCorner: CGFloat, completion: (() -> Void)?) {
    let page = CGRect(origin: .zero, size: screen == .zero ? cardFrame.size : screen)
    pose = DeckTransitionPose(pageFrame: page, cardFrame: cardFrame, pageCorner: screenCorner, cardCorner: cardCorner)
    phase = .openingCard(tabID: tabID)
    animator.set(1)
    let done: () -> Void = { [weak self] in
      completion?()
      self?.finish()
    }
    if reduceMotion {
      animator.ease(to: 0, duration: Motion.fadeDuration, completion: done)
    } else {
      animator.animate(to: 0, token: Motion.layout, completion: done)
    }
  }

  public func finish() {
    animator.stop()
    phase = .idle
    pose = nil
    target = nil
    basePose = nil
  }

  private func fallbackCard(in screen: CGSize) -> CGRect {
    let geometry = DeckGeometry(screen: screen, safeTop: 0)
    return geometry.cardFrame(0)
  }
}
