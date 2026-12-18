import ArdiaDesign
import CoreGraphics
import Testing
@testable import ArdiaShell

struct VoiceHoldTests {
  let model = AppModel(core: PreviewCoreServices.demo(), signer: SignedWith(key: "secret"), toastClock: ManualClock())

  @Test func `holding + opens search from that + in hold mode and relays the finger`() {
    var heard: [VoiceHoldEvent] = []
    model.holdPlus(.touchDown, anchor: .startPlus, incognito: false)
    model.holdPlus(.began(CGPoint(x: 200, y: 820)), anchor: .startPlus, incognito: false)
    #expect(model.shell.search == SearchSession(anchor: .startPlus, voice: .hold))
    model.holdPlus(.moved(CGPoint(x: 200, y: 720)), anchor: .startPlus, incognito: false)
    model.voiceHold.attach { heard.append($0) }
    model.holdPlus(.ended, anchor: .startPlus, incognito: false)
    #expect(heard == [.moved(distance: 100), .lifted])
    #expect(!model.voiceHold.isHolding)
  }

  @Test func `holding does nothing when the setting is off or search is already open`() {
    model.holdsPlusToSpeak = false
    model.holdPlus(.began(.zero), anchor: .barPlus, incognito: false)
    #expect(model.shell.search == nil)
    model.holdsPlusToSpeak = true
    model.send(.openSearch(SearchSession(anchor: .address)))
    model.holdPlus(.began(.zero), anchor: .barPlus, incognito: false)
    #expect(model.shell.search == SearchSession(anchor: .address))
    #expect(!model.voiceHold.isHolding)
  }

  @Test func `a lost touch reaches the stage as an interruption and nothing after it`() {
    var heard: [VoiceHoldEvent] = []
    model.holdPlus(.began(.zero), anchor: .barPlus, incognito: true)
    #expect(model.shell.search?.incognito == true)
    model.voiceHold.attach { heard.append($0) }
    model.holdPlus(.cancelled, anchor: .barPlus, incognito: true)
    model.holdPlus(.ended, anchor: .barPlus, incognito: true)
    #expect(heard == [.interrupted])
  }

  @Test func `a tap that ends a hold does not also open search`() {
    var taps = 0
    model.holdPlus(.touchDown, anchor: .deckPlus, incognito: false)
    model.holdPlus(.began(.zero), anchor: .deckPlus, incognito: false)
    model.holdPlus(.ended, anchor: .deckPlus, incognito: false)
    model.tapPlus { taps += 1 }
    model.holdPlus(.touchDown, anchor: .deckPlus, incognito: false)
    model.tapPlus { taps += 1 }
    #expect(taps == 1)
  }

  @Test func `asking for the menu reaches only the + that was held`() {
    model.requestPlusMenu(from: .barPlus)
    let first = model.plusMenuRequest
    model.requestPlusMenu(from: .barPlus)
    #expect(first?.anchor == .barPlus)
    #expect(model.plusMenuRequest != first)
    model.requestPlusMenu(from: nil)
    #expect(model.plusMenuRequest?.anchor == .barPlus)
  }

  @Test func `launch arguments script voice for captures`() {
    let options = LaunchOptions(arguments: [
      "-ArdiaVoiceWords", "apple dot com", "-ArdiaVoiceAccess", "notAsked", "-ArdiaVoiceAnswer", "denied",
      "-ArdiaVoiceEntry", "handsFree", "-ArdiaVoiceFile", "/tmp/weather.caf",
    ])
    #expect(options.voice == VoiceScript(words: ["apple", "dot", "com"], access: .notAsked, answer: .denied))
    #expect(options.search?.voice == .handsFree)
    #expect(options.voiceFile == "/tmp/weather.caf")
    #expect(LaunchOptions(arguments: ["-ArdiaVoiceAccess", "sometimes", "-ArdiaVoiceFile", "weather.caf"]).voice == nil)
    #expect(LaunchOptions(arguments: ["-ArdiaVoiceFile", "weather.caf"]).voiceFile == nil)
  }
}
