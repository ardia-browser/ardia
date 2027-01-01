#if canImport(UIKit) && canImport(MediaPlayer)
import AVFoundation
import AVKit
import ArdiaDesign
import MediaPlayer
import SwiftUI
import WebKit

public final class VideoGestures: UIView, UIGestureRecognizerDelegate {
  public private(set) static var orientations = UIInterfaceOrientationMask.allButUpsideDown
  private static var search: Task<Void, Never>?
  private static let aboveControls: CGFloat = 116

  private weak var webView: WKWebView?
  private var page: WKFrameInfo
  private weak var surface: UIView?
  private weak var scene: UIWindowScene?
  private let pan = UIPanGestureRecognizer()
  private let peek = UITapGestureRecognizer()
  private let hud = VideoGestureReading()
  private lazy var reading = UIHostingController(rootView: VideoGestureHUD(reading: hud))
  private let volume = MPVolumeView(frame: CGRect(x: -2000, y: -2000, width: 10, height: 10))
  private let rotate = UIButton(configuration: .glass())
  private var gesture: VideoGesture?
  private var startLevel: CGFloat = 0
  private var touches = 0
  private var seeks = 0
  private var canSeek = true
  private var clock: VideoClock?
  private var seekTravel: CGFloat?
  private var brightness = VideoBrightness()
  private var orientationBefore: UIInterfaceOrientationMask?
  private var hidesHUD: Task<Void, Never>?
  private var hidesRotate: Task<Void, Never>?

  static func follow(_ webView: WKWebView, in page: WKFrameInfo) {
    search?.cancel()
    search = Task { [weak webView] in
      for _ in 0..<30 {
        guard let webView, !Task.isCancelled else { return }
        if let surface = playerSurface() {
          guard let shown = surface.subviews.lazy.compactMap({ $0 as? VideoGestures }).first else { return VideoGestures(webView, page).cover(surface) }
          (shown.webView, shown.page) = (webView, page)
          return
        }
        try? await Task.sleep(for: .milliseconds(100))
      }
    }
  }

  private static func controllers(in window: UIWindow) -> [UIViewController] {
    window.rootViewController.map { Array(sequence(first: $0, next: \.presentedViewController)) } ?? []
  }

  private static func playerSurface() -> UIView? {
    func hasPlayer(_ controller: UIViewController) -> Bool {
      controller is AVPlayerViewController || controller.children.contains(where: hasPlayer)
    }
    let windows = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.flatMap(\.windows)
    return windows.filter { !$0.isHidden }.compactMap { window -> UIView? in
      let shown = controllers(in: window)
      guard shown.count > 1, shown.contains(where: hasPlayer), let top = shown.last, !top.isBeingPresented, !top.isBeingDismissed, let view = top.viewIfLoaded,
        view.window === window, view.bounds.size == window.bounds.size else { return nil }
      return view
    }.last
  }

  private init(_ webView: WKWebView, _ page: WKFrameInfo) {
    self.webView = webView
    self.page = page
    super.init(frame: .zero)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) { nil }

  private func cover(_ surface: UIView) {
    self.surface = surface
    scene = surface.window?.windowScene
    frame = surface.bounds
    autoresizingMask = [.flexibleWidth, .flexibleHeight]
    overrideUserInterfaceStyle = .dark
    pan.addTarget(self, action: #selector(panned))
    pan.maximumNumberOfTouches = 1
    peek.addTarget(self, action: #selector(showRotate))
    peek.cancelsTouchesInView = false
    for recognizer in [pan, peek] {
      recognizer.delegate = self
      surface.addGestureRecognizer(recognizer)
    }
    volume.alpha = 0.01
    addSubview(volume)
    reading.view.backgroundColor = .clear
    reading.view.frame = bounds
    reading.view.autoresizingMask = autoresizingMask
    addSubview(reading.view)
    rotate.configuration?.image = UIImage(systemName: "rotate.right")
    rotate.configuration?.baseForegroundColor = .white
    rotate.accessibilityLabel = String(localized: "Rotate")
    rotate.addTarget(self, action: #selector(rotated), for: .touchUpInside)
    rotate.translatesAutoresizingMaskIntoConstraints = false
    addSubview(rotate)
    surface.addSubview(self)
    let hugsEdge = rotate.trailingAnchor.constraint(equalTo: trailingAnchor)
    hugsEdge.priority = .defaultLow
    NSLayoutConstraint.activate([
      hugsEdge,
      rotate.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -Spacing.medium),
      rotate.trailingAnchor.constraint(lessThanOrEqualTo: safeAreaLayoutGuide.trailingAnchor),
      rotate.bottomAnchor.constraint(equalTo: safeAreaLayoutGuide.bottomAnchor, constant: -Self.aboveControls),
      rotate.widthAnchor.constraint(equalToConstant: 44),
      rotate.heightAnchor.constraint(equalToConstant: 44),
    ])
    let center = NotificationCenter.default
    center.addObserver(self, selector: #selector(left), name: UIApplication.willResignActiveNotification, object: nil)
    center.addObserver(self, selector: #selector(returned), name: UIApplication.didBecomeActiveNotification, object: nil)
    showRotate()
  }

  public override func hitTest(_ point: CGPoint, with event: UIEvent?) -> UIView? {
    let hit = super.hitTest(point, with: event)
    return hit?.isDescendant(of: rotate) == true ? hit : nil
  }

  public override func didMoveToWindow() {
    super.didMoveToWindow()
    guard window == nil else { return }
    show(brightness.ended())
    pan.view?.removeGestureRecognizer(pan)
    peek.view?.removeGestureRecognizer(peek)
    if let orientationBefore {
      turn(to: orientationBefore)
      allow(.allButUpsideDown)
    }
    removeFromSuperview()
  }

  @objc private func left() { show(brightness.left()) }

  @objc private func returned() { show(brightness.returned(to: scene?.screen.brightness ?? 0)) }

  private func show(_ level: CGFloat?) {
    if let level { scene?.screen.brightness = level }
  }

  @objc private func rotated() {
    guard let scene else { return }
    let landscape = scene.effectiveGeometry.interfaceOrientation.isLandscape
    if orientationBefore == nil { orientationBefore = landscape ? .landscape : .portrait }
    turn(to: landscape ? .portrait : .landscapeRight)
    showRotate()
  }

  private func allow(_ mask: UIInterfaceOrientationMask) {
    Self.orientations = mask
    scene?.windows.flatMap(Self.controllers).forEach { $0.setNeedsUpdateOfSupportedInterfaceOrientations() }
  }

  private func turn(to mask: UIInterfaceOrientationMask) {
    allow(mask)
    scene?.requestGeometryUpdate(.iOS(interfaceOrientations: mask))
  }

  @objc private func showRotate() {
    hidesRotate?.cancel()
    UIView.animate(withDuration: 0.2) { self.rotate.alpha = 1 }
    guard !UIAccessibility.isVoiceOverRunning else { return }
    hidesRotate = Task { [weak self] in
      try? await Task.sleep(for: .seconds(3))
      guard !Task.isCancelled else { return }
      UIView.animate(withDuration: 0.25) { self?.rotate.alpha = 0 }
    }
  }

  public func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
    guard !sequence(first: touch.view, next: { $0?.superview }).contains(where: { $0 is UIControl }) else { return false }
    if recognizer === pan {
      touches += 1
      canSeek = true
      readClock { [touches] in if $0.touches == touches { $0.canSeek = $1 != nil } }
    }
    return true
  }

  public override func gestureRecognizerShouldBegin(_ recognizer: UIGestureRecognizer) -> Bool {
    guard recognizer === pan, let surface else { return true }
    let moved = pan.translation(in: surface), now = pan.location(in: surface)
    gesture = VideoGesture.begins(at: CGPoint(x: now.x - moved.x, y: now.y - moved.y), velocity: pan.velocity(in: surface), in: surface.bounds.size)
    return gesture != nil && (gesture != .seek || canSeek)
  }

  public func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldBeRequiredToFailBy other: UIGestureRecognizer) -> Bool {
    recognizer === pan && !(other is UITapGestureRecognizer || other is UILongPressGestureRecognizer || other is UIPinchGestureRecognizer)
  }

  public func gestureRecognizer(_ recognizer: UIGestureRecognizer, shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer) -> Bool {
    recognizer === peek
  }

  @objc private func panned() {
    guard let surface, let gesture else { return }
    if pan.state == .began { begin(gesture) }
    if pan.state == .began || pan.state == .changed { move(gesture, by: pan.translation(in: surface), in: surface.bounds.size) }
    guard pan.state == .ended || pan.state == .cancelled else { return }
    if pan.state == .ended, gesture == .seek { seek(by: pan.translation(in: surface).x) }
    self.gesture = nil
    hidesHUD = Task { [hud] in
      try? await Task.sleep(for: .milliseconds(700))
      if !Task.isCancelled { hud.isShown = false }
    }
  }

  private var volumeSlider: UISlider? { volume.subviews.lazy.compactMap { $0 as? UISlider }.first }

  private func begin(_ gesture: VideoGesture) {
    hidesHUD?.cancel()
    switch gesture {
    case .brightness: startLevel = scene?.screen.brightness ?? 0
    case .volume:
      let shown = volumeSlider?.value ?? 0
      startLevel = CGFloat(shown > 0 ? shown : AVAudioSession.sharedInstance().outputVolume)
    case .seek:
      hud.isShown = false
      (clock, seekTravel) = (nil, nil)
      seeks += 1
      readClock { [seeks] in
        guard $0.seeks == seeks else { return }
        $0.clock = $1
        if let travel = $0.seekTravel { $0.seek(by: travel) }
      }
    }
  }

  private func readClock(_ then: @escaping (VideoGestures, VideoClock?) -> Void) {
    webView?.callAsyncJavaScript(PageScripts.fullScreenClock, arguments: [:], in: page, in: .world(name: PageScripts.mediaWorldName)) { [weak self] result in
      if let self { then(self, VideoClock(try? result.get())) }
    }
  }

  private func seek(by travel: CGFloat) {
    seekTravel = travel
    guard let clock else { return }
    let target = clock.target(travelled: travel, width: bounds.width)
    webView?.callAsyncJavaScript(PageScripts.fullScreenSeek, arguments: ["target": target, "expected": clock.load], in: page, in: .world(name: PageScripts.mediaWorldName)) { _ in }
  }

  private func move(_ gesture: VideoGesture, by travelled: CGPoint, in size: CGSize) {
    let level = VideoGesture.level(from: startLevel, travelled: travelled.y, height: size.height)
    let percent = Double(level).formatted(.percent.precision(.fractionLength(0)))
    switch gesture {
    case .brightness:
      show(brightness.chose(level, over: scene?.screen.brightness ?? level))
      hud.show("sun.max.fill", percent, String(localized: "Brightness"), level)
    case .volume:
      volumeSlider?.setValue(Float(level), animated: false)
      volumeSlider?.sendActions(for: .valueChanged)
      hud.show(level > 0 ? "speaker.wave.2.fill" : "speaker.slash.fill", percent, String(localized: "Volume"), level)
    case .seek:
      guard let clock else { return }
      let target = clock.target(travelled: travelled.x, width: size.width)
      hud.show(
        target < clock.position ? "backward.fill" : "forward.fill", "\(VideoGesture.time(target)) / \(VideoGesture.time(clock.duration))",
        VideoGesture.change(target - clock.position), target / clock.duration)
    }
  }
}

@Observable
private final class VideoGestureReading {
  var isShown = false
  var symbol = ""
  var title = ""
  var detail = ""
  var fraction = 0.0

  func show(_ symbol: String, _ title: String, _ detail: String, _ fraction: Double) {
    (self.symbol, self.title, self.detail, self.fraction) = (symbol, title, detail, fraction)
    isShown = true
  }
}

private struct VideoGestureHUD: View {
  let reading: VideoGestureReading

  var body: some View {
    VStack(spacing: Spacing.hairline) {
      Image(symbol: reading.symbol).textRole(.heading)
      Text(reading.title).textRole(.title).monospacedDigit()
      Text(reading.detail).textRole(.caption).monospacedDigit().opacity(0.8)
      ProgressView(value: reading.fraction).tint(.white).frame(width: 160).padding(.top, Spacing.tight)
    }
    .foregroundStyle(.white)
    .padding(.horizontal, Spacing.large)
    .padding(.vertical, Spacing.page)
    .background(.thinMaterial, in: .rect(cornerRadius: CornerTier.panel.radius))
    .environment(\.colorScheme, .dark)
    .opacity(reading.isShown ? 1 : 0)
    .animation(.easeOut(duration: 0.2), value: reading.isShown)
    .frame(maxWidth: .infinity, maxHeight: .infinity)
    .ignoresSafeArea()
    .accessibilityHidden(true)
  }
}
#endif
