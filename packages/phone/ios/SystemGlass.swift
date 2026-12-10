import ArdiaDesign
import ExpoModulesCore
import SwiftUI
import UIKit

struct SystemGlassShape: Equatable {
  var radius: CGFloat?
  var squareBottom = false

  func corners(radius override: CGFloat? = nil, height: CGFloat) -> UICornerConfiguration {
    guard let resolved = override ?? radius else { return .capsule() }
    let top = UICornerRadius.fixed(Double(min(resolved, height / 2)))
    return squareBottom ? .uniformEdges(topRadius: top, bottomRadius: .fixed(0)) : .uniformCorners(radius: top)
  }
}

final class SystemGlassView: ExpoView {
  let glass = UIVisualEffectView(effect: nil)
  var shape = SystemGlassShape() { didSet { if shape != oldValue { setNeedsLayout() } } }
  var incognito = false { didSet { if incognito != oldValue { restyle() } } }
  var dark: Bool? { didSet { if dark != oldValue { restyle() } } }
  var tint: UIColor? { didSet { if tint != oldValue { restyle() } } }
  var interactive = false { didSet { if interactive != oldValue { restyle() } } }
  var backdrop = false { didSet { if backdrop != oldValue { restyle() } } }
  var shown = true
  var shownMs: Double = 0
  private var effectShown = false
  private var materializesOnWindow = false
  private var held: (frame: CGRect, radius: CGFloat)?
  private var emerging: UIViewPropertyAnimator?

  required init(appContext: AppContext? = nil) {
    super.init(appContext: appContext)
    accessibilityElementsHidden = true
    addSubview(glass)
    restyle()
  }

  override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
    interactive && effectShown && glass.frame.contains(point) ? glass : nil
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    guard emerging == nil, held == nil else { return }
    UIView.performWithoutAnimation {
      glass.frame = bounds
      glass.cornerConfiguration = shape.corners(height: bounds.height)
    }
  }

  func propsDidUpdate() {
    guard shown != effectShown else { return }
    effectShown = shown
    guard shownMs > 0 else {
      materializesOnWindow = false
      UIView.performWithoutAnimation { glass.effect = shown ? makeEffect() : nil }
      return
    }
    guard window != nil else {
      materializesOnWindow = true
      return
    }
    materialize()
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    guard window != nil, materializesOnWindow else { return }
    materializesOnWindow = false
    materialize()
  }

  private func materialize() {
    let effect = effectShown ? makeEffect() : nil
    guard shownMs > 0 else {
      UIView.performWithoutAnimation { glass.effect = effect }
      return
    }
    UIView.animate(springDuration: shownMs / 1000, bounce: 0) { [glass] in glass.effect = effect }
  }

  func hold(at frame: CGRect, radius: CGFloat) {
    emerging?.stopAnimation(true)
    emerging = nil
    held = (frame, radius)
    UIView.performWithoutAnimation {
      glass.frame = frame
      glass.cornerConfiguration = shape.corners(radius: radius, height: frame.height)
    }
  }

  func emerge(on timing: Spring) {
    guard held != nil else { return }
    held = nil
    let target = bounds
    let corners = shape.corners(height: target.height)
    let animator = UIViewPropertyAnimator(duration: 0, timingParameters: UISpringTimingParameters(duration: timing.duration, bounce: timing.bounce))
    animator.addAnimations { [glass] in
      glass.frame = target
      glass.cornerConfiguration = corners
    }
    animator.addCompletion { [weak self] _ in
      self?.emerging = nil
      self?.setNeedsLayout()
    }
    emerging = animator
    animator.startAnimation()
  }

  func release() {
    held = nil
    emerging?.stopAnimation(true)
    emerging = nil
    setNeedsLayout()
  }

  private func restyle() {
    glass.overrideUserInterfaceStyle = incognito ? .dark : dark.map { $0 ? .dark : .light } ?? .unspecified
    glass.isUserInteractionEnabled = interactive
    guard effectShown else { return }
    glass.effect = makeEffect()
  }

  private func makeEffect() -> UIVisualEffect {
    if backdrop { return UIBlurEffect(style: .systemThickMaterial) }
    let effect = UIGlassEffect(style: .regular)
    effect.tintColor = tint
    effect.isInteractive = interactive
    return effect
  }
}

public final class SystemGlassModule: Module {
  public func definition() -> ModuleDefinition {
    Name("ArdiaPhoneSystemGlass")

    View(SystemGlassView.self) {
      ViewName("SystemGlass")
      Prop("incognito") { (view: SystemGlassView, value: Bool?) in view.incognito = value ?? false }
      Prop("dark") { (view: SystemGlassView, value: Bool?) in view.dark = value }
      Prop("tint") { (view: SystemGlassView, value: UIColor?) in view.tint = value }
      Prop("interactive") { (view: SystemGlassView, value: Bool?) in view.interactive = value ?? false }
      Prop("backdrop") { (view: SystemGlassView, value: Bool?) in view.backdrop = value ?? false }
      Prop("radius") { (view: SystemGlassView, value: Double?) in view.shape.radius = value.map { CGFloat($0) } }
      Prop("squareBottom") { (view: SystemGlassView, value: Bool?) in view.shape.squareBottom = value ?? false }
      Prop("shown") { (view: SystemGlassView, value: Bool?) in view.shown = value ?? true }
      Prop("shownMs") { (view: SystemGlassView, value: Double?) in view.shownMs = value ?? 0 }
      OnViewDidUpdateProps { (view: SystemGlassView) in
        MainActor.assumeIsolated { view.propsDidUpdate() }
      }
    }
  }
}

extension UIView {
  func firstSystemGlass() -> SystemGlassView? {
    if let glass = self as? SystemGlassView, !glass.backdrop { return glass }
    for child in subviews {
      if let found = child.firstSystemGlass() { return found }
    }
    return nil
  }
}
