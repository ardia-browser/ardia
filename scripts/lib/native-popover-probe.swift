import AppKit

final class AnchorWindow: NSWindow {
  var keyRequests = 0
  override func makeKey() { keyRequests += 1 }
}

final class PopoverTestApp: NSApplication {
  lazy var anchor = AnchorWindow(
    contentRect: NSRect(x: 0, y: 0, width: 900, height: 600),
    styleMask: [.titled], backing: .buffered, defer: false)
  var selected: NSWindow?
  override var keyWindow: NSWindow? { selected }
  var events: [String] = []
}

@main
struct NativePopoverProbe {
  static func checkDownloadGestures(_ window: NSWindow) {
    let json = #"""
      {"items":[{"id":"1","name":"report.pdf","status":"1 KB","path":"/report.pdf",
        "paused":false,"blocked":false,"done":true,"exists":true,"downloading":false}],
        "clearable":false,"clear":"Clear","all":"Show All"}
      """#
    let body = try! JSONDecoder().decode(DownloadsBody.self, from: Data(json.utf8))
    var actions: [String] = []
    let panel = DownloadsPanel(body: body, press: { actions.append($0) }, secondary: { actions.append($0) })
    var checks: [(Bool) -> Void] = []
    panel.verify = { item, reply in
      precondition(item.path == "/report.pdf")
      checks.append(reply)
    }
    let controller = panel.makeController(glass: false)
    window.contentView = controller.view
    window.level = NSWindow.Level(rawValue: -1000000)
    window.alphaValue = 0
    window.orderBack(nil)
    defer { window.orderOut(nil) }
    controller.view.layoutSubtreeIfNeeded()
    func find<T: NSView>(_ type: T.Type, in view: NSView) -> T? {
      if let match = view as? T { return match }
      return view.subviews.lazy.compactMap { find(type, in: $0) }.first
    }
    let row = find(DownloadRow.self, in: controller.view)!
    var files: [URL] = []
    row.startSession = { _, drag, event in
      precondition(event.type == .leftMouseDragged)
      files.append(drag.item as! URL)
    }
    let label = find(NSTextField.self, in: row)!
    let point = label.convert(NSPoint(x: 4, y: label.bounds.midY), to: nil)
    func send(_ type: NSEvent.EventType, dx: CGFloat = 0) {
      let event = NSEvent.mouseEvent(
        with: type, location: NSPoint(x: point.x + dx, y: point.y), modifierFlags: [],
        timestamp: 1, windowNumber: window.windowNumber, context: nil, eventNumber: 1,
        clickCount: 1, pressure: 1)!
      window.sendEvent(event)
    }
    send(.leftMouseDown)
    send(.leftMouseDragged, dx: 1)
    send(.leftMouseUp, dx: 1)
    send(.rightMouseDown)
    send(.rightMouseUp)
    let reveal = find(ClosureButton.self, in: row)!
    reveal.alphaValue = 1
    let center = reveal.convert(NSPoint(x: reveal.bounds.midX, y: reveal.bounds.midY), to: row.superview)
    precondition(row.hitTest(center) === reveal)
    reveal.performClick(nil)
    precondition(actions == ["open:1", "row:1", "reveal:1"], "row actions: \(actions)")
    precondition(checks.isEmpty)
    actions.removeAll()
    send(.leftMouseDown)
    send(.leftMouseDragged, dx: 20)
    send(.leftMouseUp)
    precondition(actions.isEmpty, "a drag released over its row must not open the file")
    send(.leftMouseDown)
    send(.leftMouseDragged, dx: 20)
    send(.leftMouseDragged, dx: 25)
    precondition(checks.count == 2)
    checks[0](true)
    checks[1](false)
    send(.leftMouseUp)
    precondition(files.isEmpty && actions.isEmpty, "ignore stale checks and deleted files")
    send(.leftMouseDown)
    send(.leftMouseDragged, dx: 20)
    checks[2](true)
    send(.leftMouseUp)
    precondition(files == [URL(fileURLWithPath: "/report.pdf")] && actions.isEmpty)
    for state in [#""exists":false,"downloading":false"#, #""exists":true,"downloading":true"#] {
      let disabled = json.replacingOccurrences(
        of: #""done":true,"exists":true,"downloading":false"#, with: #""done":false,"# + state)
      let body = try! JSONDecoder().decode(DownloadsBody.self, from: Data(disabled.utf8))
      let panel = DownloadsPanel(body: body, press: { _ in preconditionFailure() }, secondary: { _ in })
      panel.verify = { _, _ in preconditionFailure("ineligible row requested a drag") }
      window.contentView = panel.makeController(glass: false).view
      window.contentView!.layoutSubtreeIfNeeded()
      send(.leftMouseDown)
      send(.leftMouseDragged, dx: 20)
      send(.leftMouseUp)
    }
  }

  static func checkDownloadHistory(_ window: NSWindow) {
    let items = (0..<240).map { (index: Int) -> DownloadItem in
      DownloadItem(
        id: String(index), name: "Report \(index).pdf", status: "2 MB", path: "", identity: nil,
        progress: index == 0 ? Float(0.5) : nil, paused: false, blocked: false, done: index != 0,
        exists: true, downloading: index == 0)
    }
    for count in [7, 8] {
      let active = items.prefix(count).map { item in
        DownloadItem(
          id: item.id, name: item.name, status: item.status, path: "", identity: nil,
          progress: 0.5, paused: false, blocked: false, done: false, exists: true, downloading: true)
      }
      let body = DownloadsBody(items: active, clearable: true, clear: "clear", all: "all")
      let panel = DownloadsPanel(body: body, press: { _ in }, secondary: { _ in })
      window.contentViewController = panel.makeController(glass: false)
      window.contentView!.layoutSubtreeIfNeeded()
      precondition(DownloadsPanel.rowsBuiltBeforeShowing <= count, "built active downloads twice")
    }
    let body = DownloadsBody(items: items, clearable: true, clear: "clear", all: "all")
    var actions: [String] = []
    let panel = DownloadsPanel(body: body, press: { actions.append($0) }, secondary: { _ in })
    let controller = panel.makeController(glass: false)
    window.contentViewController = controller
    window.level = NSWindow.Level(rawValue: -1000000)
    window.alphaValue = 0
    window.orderBack(nil)
    defer { window.orderOut(nil) }
    func descendants<T: NSView>(_ type: T.Type, in view: NSView) -> [T] {
      if let match = view as? T { return [match] }
      return view.subviews.flatMap { descendants(type, in: $0) }
    }
    let scroll = descendants(NSScrollView.self, in: controller.view).first!
    let document = scroll.documentView!
    func shownRows() -> [DownloadRow] {
      controller.view.layoutSubtreeIfNeeded()
      let rows = descendants(DownloadRow.self, in: document)
      precondition(rows.count <= 16, "laid out \(rows.count) download rows for one screen")
      return rows.filter { !$0.visibleRect.isEmpty }
    }
    var drained = false
    DispatchQueue.main.async { drained = true }
    while !drained { RunLoop.main.run(mode: .default, before: .distantFuture) }
    let first = shownRows()
    precondition(first.contains { $0.accessibilityLabel() == "Report 0.pdf, 2 MB" })
    var updated = items
    updated[0] = DownloadItem(
      id: "0", name: "Report 0.pdf", status: "3 MB", path: "", identity: nil,
      progress: 0.75, paused: false, blocked: false, done: false, exists: true, downloading: true)
    precondition(panel.refresh(with: DownloadsBody(items: updated, clearable: true, clear: "clear", all: "all")))
    precondition(descendants(NSProgressIndicator.self, in: document).first?.doubleValue == 0.75)
    document.scrollToEndOfDocument(nil)
    let last = shownRows().first { $0.accessibilityLabel() == "Report 239.pdf, 2 MB" }!
    let point = last.convert(NSPoint(x: 30, y: last.bounds.midY), to: nil)
    for type in [NSEvent.EventType.leftMouseDown, .leftMouseUp] {
      window.sendEvent(NSEvent.mouseEvent(
        with: type, location: point, modifierFlags: [], timestamp: 1,
        windowNumber: window.windowNumber, context: nil, eventNumber: 1,
        clickCount: 1, pressure: 1)!)
    }
    precondition(actions == ["open:239"], "last row actions: \(actions)")
    withExtendedLifetime(panel) {}
  }

  static func main() {
    let app = PopoverTestApp.shared as! PopoverTestApp
    app.setActivationPolicy(.prohibited)
    precondition(app.keyWindow == nil)
    precondition(!app.anchor.isVisible)
    app.selected = app.anchor
    checkDownloadHistory(AnchorWindow(
      contentRect: NSRect(x: 0, y: 0, width: 300, height: 458),
      styleMask: [.borderless], backing: .buffered, defer: false))
    checkDownloadGestures(AnchorWindow(
      contentRect: NSRect(x: 0, y: 0, width: 300, height: 150),
      styleMask: [.borderless], backing: .buffered, defer: false))
    for origin in [CGFloat(0), -1440, 1920] {
      let frame = NSRect(x: origin, y: 0, width: 1440, height: 900)
      for (x, expected) in [(22, 48), (48, 48), (540, 540), (1392, 1392), (1418, 1392)] {
        let rect = NSRect(x: origin + CGFloat(x) - 15, y: 100, width: 30, height: 30)
        let adjusted = PopoverHost.adjustedAnchor(rect, visibleFrame: frame)
        precondition(adjusted == rect.offsetBy(dx: CGFloat(expected - x), dy: 0))
      }
    }
    if let screen = NSScreen.main, let view = app.anchor.contentView {
      let frame = screen.visibleFrame
      let width = view.bounds.width
      let height = view.bounds.height
      for (origin, x, expected) in [
        (frame.minX, 22.0, frame.minX + 48),
        (frame.minX + 80, 22.0, frame.minX + 102),
        (frame.maxX - width, width - 22, frame.maxX - 48),
      ] {
        app.anchor.setFrameOrigin(NSPoint(x: origin, y: frame.midY - height / 2))
        let rect = PopoverHost.rect([x - 15, 100, 30, 30], in: view)
        let placed = app.anchor.convertToScreen(view.convert(rect, to: nil))
        precondition(abs(placed.midX - expected) < 0.01, "Unexpected pointer at \(placed.midX), wanted \(expected)")
        precondition(rect.minY == height - 130 && rect.size == NSSize(width: 30, height: 30))
      }
    }
    let context = Unmanaged.passUnretained(app).toOpaque()
    let panels = [
      ("downloads", #"{"items":[],"clearable":false,"clear":"Clear","all":"Show All"}"#),
      ("site", #"{"actions":[],"extensions":[],"manage":"Manage","chip":{"id":"a","symbol":"lock","title":"Site","tone":"normal"},"more":"More"}"#),
    ]
    for (kind, body) in panels {
      func payload(y: Int) -> String {
        """
        {"kind":"\(kind)","body":\(body),"anchor":[10,\(y),30,30],"edge":"above","dark":false,"glass":false}
        """
      }
      func show() {
        app.events = []
        app.selected = app.anchor
        ardiaPopoverShow(payload(y: 530), context, nil) { context, text in
          let app = Unmanaged<PopoverTestApp>.fromOpaque(context!).takeUnretainedValue()
          app.events.append(String(cString: text!))
        }
      }
      show()
      let afterShow = app.events
      ardiaPopoverUpdate(payload(y: 540))
      ardiaPopoverClose()
      precondition(afterShow == ["closed"] && app.events == afterShow, "\(kind) must close exactly once")

      app.anchor.level = NSWindow.Level(rawValue: -1000000)
      app.anchor.alphaValue = 0
      app.anchor.orderBack(nil)
      show()
      precondition(app.events.isEmpty, "\(kind) must open before switching windows")
      app.selected = NSWindow()
      app.anchor.keyRequests = 0
      NotificationCenter.default.post(name: NSApplication.didResignActiveNotification, object: app)
      precondition(app.events == ["closed"], "\(kind) must close on deactivation")
      precondition(app.anchor.keyRequests == 0, "\(kind) must not take focus back from another window")
      app.anchor.orderOut(nil)
    }
    checkClassicArrowAndSizing(app, context: context)
  }

  static func downloadsBodyJson(count: Int) -> String {
    let items = (0..<count).map { i in
      """
      {"id":"\(i)","name":"Download-\(i).pdf","status":"1.2 MB","path":"","paused":false,"blocked":false,"done":true,"exists":true,"downloading":false}
      """
    }.joined(separator: ",")
    return """
    {"items":[\(items)],"clearable":\(count > 0 ? "true" : "false"),"clear":"Clear","all":"Show All"}
    """
  }

  static func checkClassicArrowAndSizing(_ app: PopoverTestApp, context: UnsafeMutableRawPointer) {
    if let screen = NSScreen.main {
      let visible = screen.visibleFrame
      let size = app.anchor.frame.size
      app.anchor.setFrameOrigin(
        NSPoint(x: visible.midX - size.width / 2, y: visible.midY - size.height / 2))
    }
    let anchorHeight = Int(app.anchor.contentView?.bounds.height ?? 600)
    app.anchor.level = NSWindow.Level(rawValue: -1000000)
    app.anchor.alphaValue = 0
    app.anchor.orderBack(nil)
    defer {
      ardiaPopoverClose()
      app.anchor.orderOut(nil)
    }
    let siteBody = #"{"actions":[{"id":"copy","symbol":"link","title":"Copy","on":false}],"extensions":[],"manage":"Manage","rows":[{"id":"cam","symbol":"video.fill","title":"Camera","value":"Ask","on":false,"clickable":true}],"chip":{"id":"a","symbol":"lock.fill","title":"Secure","tone":"normal"},"more":"More"}"#
    let cases: [(String, String, String, Int)] = [
      ("site", siteBody, "below", 20),
      ("downloads", downloadsBodyJson(count: 0), "below", 20),
      ("downloads", downloadsBodyJson(count: 20), "below", 20),
      ("downloads", downloadsBodyJson(count: 3), "above", anchorHeight - 44),
    ]
    for (kind, body, edge, y) in cases {
      func payload(glass: Bool, dark: Bool, body overrideBody: String = body) -> String {
        """
        {"kind":"\(kind)","body":\(overrideBody),"anchor":[435,\(y),30,24],"edge":"\(edge)","dark":\(dark ? "true" : "false"),"glass":\(glass ? "true" : "false")}
        """
      }
      app.events = []
      app.selected = app.anchor
      ardiaPopoverShow(payload(glass: false, dark: true), context, nil) { context, text in
        let app = Unmanaged<PopoverTestApp>.fromOpaque(context!).takeUnretainedValue()
        app.events.append(String(cString: text!))
      }
      let popover = PopoverHost.shared.popover!
      let controller = popover.contentViewController!
      let host = controller.view as! FilledView
      host.window!.layoutIfNeeded()
      let initialOriginX = host.window!.frame.origin.x
      precondition(host.fill.alphaComponent == 1, "\(kind) Classic host must be opaque")
      precondition(
        host.layer?.backgroundColor?.alpha == 1,
        "\(kind) Classic host layer background must be opaque")
      if #available(macOS 14.0, *) {
        precondition(popover.hasFullSizeContent, "\(kind) Classic must extend into the arrow")
        precondition(
          host.bounds.height > host.safeAreaRect.height,
          "\(kind) Classic host must extend beyond safeAreaRect into the arrow")
        let edgeInset = edge == "below" ? host.safeAreaInsets.top : host.safeAreaInsets.bottom
        precondition(edgeInset > 0, "\(kind) \(edge) Classic safeAreaInsets must reserve arrow space")
        precondition(
          abs(host.safeAreaRect.width - PopoverContent.width) < 0.5,
          "\(kind) Classic safeAreaRect width must match popover width")
        precondition(
          abs(host.safeAreaRect.height - controller.preferredContentSize.height) < 1.0,
          "\(kind) Classic safeAreaRect height \(host.safeAreaRect.height) must match preferred \(controller.preferredContentSize.height)")
      }
      ardiaPopoverUpdate(payload(glass: true, dark: true))
      let glassController = popover.contentViewController!
      let glassHost = glassController.view as! FilledView
      glassHost.window!.layoutIfNeeded()
      let usesGlass = PopoverContent.usesGlass(true)
      precondition(glassHost.fill.alphaComponent == (usesGlass ? 0 : 1))
      precondition(glassHost.layer?.backgroundColor?.alpha == (usesGlass ? 0 : 1))
      if #available(macOS 14.0, *) {
        precondition(popover.hasFullSizeContent == !usesGlass)
      }
      precondition(
        abs(glassHost.window!.frame.origin.x - initialOriginX) < 0.5,
        "\(kind) \(edge) toggling to glass shifted popover origin X")
      let nextBody = kind == "downloads" ? downloadsBodyJson(count: 1) : body
      ardiaPopoverUpdate(payload(glass: false, dark: false, body: nextBody))
      let lightController = popover.contentViewController!
      let lightHost = lightController.view as! FilledView
      lightHost.window!.layoutIfNeeded()
      precondition(lightHost.fill.alphaComponent == 1)
      precondition(lightHost.layer?.backgroundColor?.alpha == 1)
      if #available(macOS 14.0, *) {
        precondition(popover.hasFullSizeContent)
        precondition(
          abs(lightHost.safeAreaRect.height - lightController.preferredContentSize.height) < 1.0,
          "\(kind) updated Classic safeAreaRect height must match preferred height")
      }
      precondition(
        abs(lightHost.window!.frame.origin.x - initialOriginX) < 0.5,
        "\(kind) \(edge) updating in Classic shifted popover origin X")
      let resizedBody = kind == "downloads" ? downloadsBodyJson(count: 20) : body
      ardiaPopoverUpdate(payload(glass: false, dark: true, body: resizedBody))
      let resizedController = popover.contentViewController!
      let resizedHost = resizedController.view as! FilledView
      resizedHost.window!.layoutIfNeeded()
      if #available(macOS 14.0, *) {
        precondition(
          abs(resizedHost.safeAreaRect.height - resizedController.preferredContentSize.height) < 1.0,
          "\(kind) resized Classic safeAreaRect height \(resizedHost.safeAreaRect.height) must match preferred \(resizedController.preferredContentSize.height)")
      }
      precondition(
        abs(resizedHost.window!.frame.origin.x - initialOriginX) < 0.5,
        "\(kind) \(edge) resizing in Classic shifted popover origin X")
      ardiaPopoverClose()
    }
  }
}
