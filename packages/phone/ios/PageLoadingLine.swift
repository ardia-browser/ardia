import ArdiaBrowser
import ExpoModulesCore
import Observation
import QuartzCore
import UIKit
import WebKit

extension Notification.Name {
  static let ardiaPageOpened = Notification.Name("ArdiaPhonePageOpened")
}

final class PageLoadingLineView: ExpoView {
  static let thickness: CGFloat = 8.0 / 3.0
  private static let fillKey = "fill"
  private static let fadeKey = "fade"

  var pageID: String? {
    didSet { if pageID != oldValue { MainActor.assumeIsolated { rebind() } } }
  }
  var color: UIColor = .tintColor {
    didSet { paint() }
  }
  var cornerRadius: CGFloat = 0 {
    didSet { if cornerRadius != oldValue { setNeedsLayout() } }
  }

  private let bar = CALayer()
  private var motion = PageLoadingMotion()
  private weak var page: WebTab?
  private weak var observedWebView: WKWebView?
  private var webViewWatch: [NSKeyValueObservation] = []
  private var watchGeneration = 0
  private var fadeGeneration = 0
  private var fadeBegins: CFTimeInterval = 0
  private var openedWatch: NSObjectProtocol?

  required init(appContext: AppContext? = nil) {
    super.init(appContext: appContext)
    isUserInteractionEnabled = false
    accessibilityElementsHidden = true
    layer.masksToBounds = true
    layer.cornerCurve = .continuous
    bar.anchorPoint = CGPoint(x: 0, y: 0.5)
    bar.opacity = 0
    bar.transform = CATransform3DMakeScale(0, 1, 1)
    layer.addSublayer(bar)
    paint()
    registerForTraitChanges([UITraitUserInterfaceStyle.self, UITraitAccessibilityContrast.self]) { (view: PageLoadingLineView, _: UITraitCollection) in
      view.paint()
    }
  }

  deinit {
    if let openedWatch { NotificationCenter.default.removeObserver(openedWatch) }
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    layer.cornerRadius = min(cornerRadius, bounds.height / 2)
    bar.bounds = CGRect(x: 0, y: 0, width: bounds.width, height: Self.thickness)
    bar.position = CGPoint(x: 0, y: bounds.height - Self.thickness / 2)
    CATransaction.commit()
  }

  override func didMoveToWindow() {
    super.didMoveToWindow()
    MainActor.assumeIsolated { rebind() }
  }

  private func paint() {
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    bar.backgroundColor = color.resolvedColor(with: traitCollection).cgColor
    CATransaction.commit()
  }

  @MainActor
  private func rebind() {
    watchGeneration += 1
    webViewWatch = []
    observedWebView = nil
    page = nil
    if let openedWatch {
      NotificationCenter.default.removeObserver(openedWatch)
      self.openedWatch = nil
    }
    guard window != nil, let pageID else {
      apply(motion.show(loading: false, progress: 0))
      return
    }
    guard let page = PhonePages.shared.page(pageID) else {
      apply(motion.show(loading: false, progress: 0))
      openedWatch = NotificationCenter.default.addObserver(forName: .ardiaPageOpened, object: nil, queue: .main) { [weak self] note in
        guard (note.userInfo?["pageId"] as? String) == pageID else { return }
        MainActor.assumeIsolated { self?.rebind() }
      }
      return
    }
    self.page = page
    watch(page, generation: watchGeneration)
  }

  @MainActor
  private func watch(_ page: WebTab, generation: Int) {
    let webView = withObservationTracking {
      page.webView
    } onChange: { [weak self] in
      Task { @MainActor [weak self] in
        guard let self, self.watchGeneration == generation, self.page === page else { return }
        self.watch(page, generation: generation)
      }
    }
    attach(webView)
  }

  @MainActor
  private func attach(_ webView: WKWebView?) {
    if webView === observedWebView, webView == nil || !webViewWatch.isEmpty { return }
    observedWebView = webView
    webViewWatch = []
    guard let webView else {
      apply(motion.show(loading: false, progress: 0))
      return
    }
    apply(motion.show(loading: webView.isLoading, progress: webView.estimatedProgress))
    webViewWatch = [
      webView.observe(\.isLoading, options: [.new]) { [weak self] view, _ in
        MainActor.assumeIsolated { self?.loadingChanged(view) }
      },
      webView.observe(\.estimatedProgress, options: [.new]) { [weak self] view, _ in
        MainActor.assumeIsolated { self?.progressChanged(view) }
      },
    ]
  }

  @MainActor
  private func loadingChanged(_ webView: WKWebView) {
    guard webView === observedWebView else { return }
    apply(webView.isLoading ? motion.began(progress: webView.estimatedProgress, reduced: reduced) : motion.ended())
  }

  @MainActor
  private func progressChanged(_ webView: WKWebView) {
    guard webView === observedWebView, webView.isLoading else { return }
    apply(motion.progressed(webView.estimatedProgress, reduced: reduced))
  }

  private var reduced: Bool { UIAccessibility.isReduceMotionEnabled }

  private var presentedFill: Double {
    let shown = bar.presentation() ?? bar
    return (shown.value(forKeyPath: "transform.scale.x") as? Double) ?? 0
  }

  @MainActor
  private func apply(_ step: PageLoadingMotion.Step?) {
    guard let step else { return }
    let timing = PageLoadingTiming.standard
    switch step {
    case .rest(let fill, let shown):
      fadeGeneration += 1
      bar.removeAllAnimations()
      setModel(fill: fill, opacity: shown ? 1 : 0)
    case .start(let to, let creep):
      fadeGeneration += 1
      bar.removeAllAnimations()
      setModel(fill: 0, opacity: 1)
      fill(from: 0, to: to, creep: creep, lead: timing.start)
    case .advance(let to, let creep):
      advance(to: to, creep: creep, timing)
    case .resume(let to, let creep):
      guard CACurrentMediaTime() < fadeBegins else { return apply(.start(to: to, creep: creep)) }
      fadeGeneration += 1
      bar.removeAnimation(forKey: Self.fadeKey)
      let shown = presentedFill
      setModel(fill: shown, opacity: 1)
      advance(to: to, creep: creep, timing)
    case .finish:
      finish(timing)
    }
  }

  private func advance(to: Double, creep: Double, _ timing: PageLoadingTiming) {
    let shown = presentedFill
    let resumed = PageLoadingMotion.resumed(presented: shown, to: to, creep: creep, reduced: reduced)
    fill(from: shown, to: resumed.to, creep: resumed.creep, lead: timing.advance)
  }

  private func setModel(fill: Double, opacity: Float) {
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    bar.transform = CATransform3DMakeScale(CGFloat(fill), 1, 1)
    bar.opacity = opacity
    CATransaction.commit()
  }

  private func fill(from: Double, to: Double, creep: Double, lead: Double) {
    let end = max(creep, to)
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    bar.transform = CATransform3DMakeScale(CGFloat(end), 1, 1)
    CATransaction.commit()
    guard !reduced else {
      bar.removeAnimation(forKey: Self.fillKey)
      return
    }
    let creeps = end > to
    let total = lead + (creeps ? PageLoadingTiming.standard.creep : 0)
    let animation = CAKeyframeAnimation(keyPath: "transform.scale.x")
    animation.values = creeps ? [from, to, end] : [from, to]
    animation.keyTimes = creeps ? [0, NSNumber(value: lead / total), 1] : [0, 1]
    animation.timingFunctions = creeps ? [Self.easeOut, Self.creepCurve] : [Self.easeOut]
    animation.duration = total
    animation.isRemovedOnCompletion = true
    bar.add(animation, forKey: Self.fillKey)
  }

  @MainActor
  private func finish(_ timing: PageLoadingTiming) {
    fadeGeneration += 1
    let generation = fadeGeneration
    let from = presentedFill
    CATransaction.begin()
    CATransaction.setCompletionBlock { [weak self] in
      MainActor.assumeIsolated {
        guard let self, self.fadeGeneration == generation else { return }
        self.motion.faded()
        self.setModel(fill: 0, opacity: 0)
      }
    }
    CATransaction.setDisableActions(true)
    bar.transform = CATransform3DMakeScale(1, 1, 1)
    bar.opacity = 0
    let fill = CABasicAnimation(keyPath: "transform.scale.x")
    fill.fromValue = reduced ? 1 : from
    fill.toValue = 1
    fill.duration = reduced ? 0 : timing.finish
    fill.timingFunction = Self.easeOut
    bar.add(fill, forKey: Self.fillKey)
    let fade = CABasicAnimation(keyPath: "opacity")
    fade.fromValue = 1
    fade.toValue = 0
    let fadeDelay = reduced ? 0 : timing.finish + timing.hold
    fadeBegins = CACurrentMediaTime() + fadeDelay
    fade.beginTime = bar.convertTime(CACurrentMediaTime(), from: nil) + fadeDelay
    fade.duration = timing.fade
    fade.fillMode = .backwards
    fade.timingFunction = Self.easeOut
    bar.add(fade, forKey: Self.fadeKey)
    CATransaction.commit()
  }

  private static let easeOut = CAMediaTimingFunction(controlPoints: 0.23, 1, 0.32, 1)
  private static let creepCurve = CAMediaTimingFunction(controlPoints: 0.1, 0.6, 0.3, 1)
}

public final class PageLoadingModule: Module {
  public func definition() -> ModuleDefinition {
    Name("ArdiaPhonePageLoading")

    View(PageLoadingLineView.self) {
      Prop("pageId") { (view: PageLoadingLineView, value: String?) in
        view.pageID = value
      }
      Prop("color") { (view: PageLoadingLineView, value: UIColor?) in
        view.color = value ?? .tintColor
      }
      Prop("cornerRadius") { (view: PageLoadingLineView, value: Double?) in
        view.cornerRadius = CGFloat(max(value ?? 0, 0))
      }
    }
  }
}
