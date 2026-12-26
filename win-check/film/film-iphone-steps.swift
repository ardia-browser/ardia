import XCTest

final class FilmSteps: XCTestCase {
  let app = XCUIApplication(bundleIdentifier: "com.shivamhwp.ardiarust")

  func testFilm() throws {
    continueAfterFailure = true
    let environment = ProcessInfo.processInfo.environment
    let data = try XCTUnwrap(environment["FILM_STEPS"].flatMap { Data(base64Encoded: $0) })
    let steps = try JSONDecoder().decode([[String]].self, from: data)
    let shots = environment["FILM_SHOTS"] ?? NSTemporaryDirectory()
    for step in steps {
      print("FILM-STEP \(step.joined(separator: " "))")
      if let problem = take(step[0], step[1], shots: shots) {
        print("FILM-PROBLEM \(step.joined(separator: " ")): \(problem)")
        return
      }
    }
    print("FILM-DONE")
  }

  func take(_ verb: String, _ value: String, shots: String) -> String? {
    switch verb {
    case "launch":
      app.launchArguments = value.split(separator: " ").map(String.init)
      app.launch()
    case "open": app.open(URL(string: "ardiarust://open?url=" + (value.addingPercentEncoding(withAllowedCharacters: .alphanumerics) ?? value))!)
    case "stop": app.terminate()
    case "home": XCUIDevice.shared.press(.home)
    case "return": app.activate()
    case "enter": app.typeText("\n")
    case "type": app.typeText(value)
    case "swipe":
      let swipes = ["up": { self.app.swipeUp(velocity: .slow) }, "down": { self.app.swipeDown(velocity: .slow) }, "left": { self.app.swipeLeft() }, "right": { self.app.swipeRight() }]
      swipes[value]?()
    case "edgeback":
      let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.005, dy: 0.5))
      let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.8, dy: 0.5))
      start.press(forDuration: 0.05, thenDragTo: end, withVelocity: 500, thenHoldForDuration: 0)
    case "edgeflick":
      let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.005, dy: 0.4))
      let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.6, dy: 0.4))
      start.press(forDuration: 0.01, thenDragTo: end, withVelocity: 1600, thenHoldForDuration: 0)
    case "hold":
      guard let element = find(value, seconds: 8, usable: false) else {
        return "not on screen, only \(parts().map(\.label).prefix(40))"
      }
      spot(element).press(forDuration: 1.2)
    case "wait": Thread.sleep(forTimeInterval: Double(value) ?? 1)
    case "shot":
      do { try XCUIScreen.main.screenshot().pngRepresentation.write(to: URL(filePath: "\(shots)-\(value).png")) } catch { return "\(error)" }
    case "absent": return find(value, seconds: 1, usable: false) == nil ? nil : "it is on screen"
    default:
      guard let element = find(value, seconds: 8, usable: verb == "tap") else {
        return "not on screen, only \(parts().map(\.label).prefix(40))"
      }
      if verb == "tap" { return tap(element) }
    }
    return nil
  }

  func tap(_ found: Found) -> String? {
    spot(found).tap()
    return nil
  }

  static let operable: Set<XCUIElement.ElementType> = [.button, .cell, .link, .menuItem, .searchField, .segmentedControl, .switch, .tab, .textField]

  struct Found {
    let type: XCUIElement.ElementType
    let frame: CGRect
    let value: String?
  }

  func parts() -> [(label: String, found: Found, isEnabled: Bool)] {
    guard let screen = try? app.snapshot() else { return [] }
    var all: [(label: String, found: Found, isEnabled: Bool)] = []
    func walk(_ part: XCUIElementSnapshot) {
      if !part.label.isEmpty { all.append((part.label, Found(type: part.elementType, frame: part.frame, value: part.value as? String), part.isEnabled)) }
      part.children.forEach(walk)
    }
    walk(screen)
    let window = screen.frame.insetBy(dx: 1, dy: 1)
    return all.filter { window.contains(CGPoint(x: $0.found.frame.midX, y: $0.found.frame.midY)) && $0.found.frame.width > 1 }
  }

  func spot(_ found: Found) -> XCUICoordinate {
    app.coordinate(withNormalizedOffset: .zero).withOffset(CGVector(dx: found.frame.midX, dy: found.frame.midY))
  }

  func find(_ label: String, seconds: TimeInterval, usable: Bool) -> Found? {
    let deadline = Date(timeIntervalSinceNow: seconds)
    repeat {
      let shown = parts().filter { $0.label.hasPrefix(label) && (!usable || $0.isEnabled) }.map(\.found)
      if let found = shown.last(where: { Self.operable.contains($0.type) }) ?? shown.last { return found }
      Thread.sleep(forTimeInterval: 0.3)
    } while Date() < deadline
    return nil
  }
}
