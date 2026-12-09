import ArdiaDesign
import SwiftUI
import UIKit

struct StageWords {
  let image: UIImage
  let text: String
  let size: CGSize
  let frame: CGRect
  let pointSize: CGFloat

  @MainActor
  func makeView() -> UIImageView {
    let view = UIImageView(image: image)
    view.bounds = CGRect(origin: .zero, size: size)
    view.layer.anchorPoint = CGPoint(x: 0, y: 0.5)
    view.isUserInteractionEnabled = false
    return view
  }
}

struct StageWordsLanding {
  var leading: CGFloat
  var midY: CGFloat
  var pointSize: CGFloat
}

final class StageLead: UIView {
  private let shape: StageMorphView
  private let rest: UIView?
  let words: UIImageView?
  let wordsText: String?
  private let wordsSize: CGFloat
  private let start: CGRect
  private var growth: UIViewPropertyAnimator?
  private var aim: UIViewPropertyAnimator?
  private var restFade: UIViewPropertyAnimator?
  private(set) var target: CGRect
  private var targetRadius: CGFloat
  private(set) var aimed = false

  static let restFade = ArdiaDesign.MotionCurve.easeOut(duration: 0.12)
  static let travel = Motion.stageDeepen

  init(look: StageMorphLook, from start: CGRect, radius: CGFloat, tint: UIColor?, interactive: Bool, rest: UIView?, words: StageWords?) {
    shape = StageMorphView(look: look, contents: nil, cardSize: start.size, fieldCenter: start.height / 2)
    self.rest = rest
    self.start = start
    target = start
    targetRadius = radius
    self.words = words?.makeView()
    wordsText = words?.text
    wordsSize = words?.pointSize ?? 0
    super.init(frame: .zero)
    isUserInteractionEnabled = false
    accessibilityElementsHidden = true
    addSubview(shape)
    UIView.performWithoutAnimation {
      shape.tintGlass(tint, interactive: interactive)
      shape.shape(to: start, radius: radius)
      if let rest { shape.carry(rest, shown: true) }
      if let view = self.words, let words {
        view.layer.position = CGPoint(x: words.frame.minX, y: words.frame.midY)
        addSubview(view)
      }
    }
  }

  required init?(coder: NSCoder) { nil }

  var anchorMidY: CGFloat { start.midY }

  var shownShape: StageMorph.Start? {
    guard let shown = shape.layer.presentation(), !shown.frame.isEmpty else { return nil }
    let lift = (layer.presentation() ?? layer).affineTransform().ty
    return StageMorph.Start(frame: shown.frame.offsetBy(dx: 0, dy: lift), radius: min(shape.shownRadius, shown.frame.height / 2))
  }

  var isMoving: Bool {
    if growth?.isRunning == true || aim?.isRunning == true { return true }
    return [layer, shape.layer].contains { !($0.animationKeys() ?? []).isEmpty }
  }

  func grow(to frame: CGRect, radius: CGFloat) {
    let centred = CGRect(x: frame.minX, y: start.midY - frame.height / 2, width: frame.width, height: frame.height)
    guard centred != target || radius != targetRadius || growth == nil else { return }
    target = centred
    targetRadius = radius
    let growth = UIViewPropertyAnimator(duration: 0, timingParameters: Self.travel.stageTimingParameters)
    growth.addAnimations { [shape] in
      shape.shape(to: centred, radius: radius)
      shape.tintGlass(nil)
    }
    growth.startAnimation()
    self.growth = growth
    guard restFade == nil, rest != nil else { return }
    let fade = Self.restFade.stageAnimator { [shape] in shape.hideFace() }
    fade.startAnimation()
    restFade = fade
  }

  func aimWords(at landing: StageWordsLanding) {
    guard let words, wordsSize > 0, !aimed else { return }
    aimed = true
    let scale = landing.pointSize / wordsSize
    let aim = UIViewPropertyAnimator(duration: 0, timingParameters: Self.travel.stageTimingParameters)
    aim.addAnimations {
      words.layer.position = CGPoint(x: landing.leading, y: landing.midY)
      words.transform = CGAffineTransform(scaleX: scale, y: scale)
    }
    aim.startAnimation()
    self.aim = aim
  }

  func lift(to fieldMidY: CGFloat) {
    transform = CGAffineTransform(translationX: 0, y: fieldMidY - start.midY)
  }

  private var shownHeight: CGFloat { (shape.layer.presentation() ?? shape.layer).bounds.height }

  var bottomAfterRide: CGFloat { start.midY + shownHeight / 2 + transform.ty }

  var followsKeyboard: Bool { layer.animation(forKey: "transform") != nil }

  func ride(bottom: CGFloat) {
    let shown = (layer.presentation() ?? layer).affineTransform().ty
    let lift = min(0, shown, bottom - (start.midY + shownHeight / 2))
    UIView.performWithoutAnimation {
      layer.removeAllAnimations()
      transform = CGAffineTransform(translationX: 0, y: lift)
    }
  }

  func rests(at rest: CGRect, within: CGFloat) -> Bool {
    growth?.isRunning != true && abs(shownHeight - rest.height) < within && abs(transform.ty - (rest.midY - start.midY)) < within
  }

  func handOff(wordsFade: ArdiaDesign.MotionCurve, then done: @escaping () -> Void) {
    UIView.performWithoutAnimation { shape.isHidden = true }
    guard let words else {
      end()
      done()
      return
    }
    let fade = wordsFade.stageAnimator { words.alpha = 0 }
    fade.addCompletion { [weak self] _ in
      self?.end()
      done()
    }
    fade.startAnimation()
  }

  func end() {
    growth?.stopAnimation(true)
    aim?.stopAnimation(true)
    restFade?.stopAnimation(true)
    removeFromSuperview()
  }
}

extension SearchStageView {
  var isCommandBar: Bool { commandTop != nil }
  var safeBottom: CGFloat { window?.safeAreaInsets.bottom ?? 0 }
  var lead: StageLead? { subviews.lazy.compactMap { $0 as? StageLead }.first }

  func startLead(from start: CGRect, radius: CGFloat, tint: UIColor?, interactive: Bool = false, rest: UIView?, words: StageWords?) {
    endLead()
    let lead = StageLead(look: look, from: start, radius: radius, tint: tint, interactive: interactive, rest: rest, words: words)
    if let panel { insertSubview(lead, belowSubview: panel) } else { addSubview(lead) }
    lead.grow(to: estimatedField(from: start), radius: corners.field(height: estimatedField(from: start).height))
  }

  func estimatedField(from start: CGRect) -> CGRect {
    let side = safeAreaInsets.left + cardPlace.cardInset
    let width = max(bounds.width - side - safeAreaInsets.right - cardPlace.cardInset, start.width)
    let height = max(fieldCenter * 2, start.height)
    return CGRect(x: side, y: start.midY - height / 2, width: width, height: height)
  }

  func takeLeadShape() -> StageMorph.Start? {
    let shown = lead?.shownShape
    endLead()
    return shown
  }

  func endLead() {
    lead?.end()
  }
}
