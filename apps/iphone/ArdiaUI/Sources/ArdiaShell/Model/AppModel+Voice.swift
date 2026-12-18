import ArdiaDesign

extension AppModel {
  public var speaksOnHold: Bool { holdsPlusToSpeak && canSearchByVoice() }

  public func plusVoice(anchor: SearchAnchorID, incognito: Bool) -> PlusVoice {
    PlusVoice(
      speaks: speaksOnHold,
      hold: { [weak self] signal in self?.holdPlus(signal, anchor: anchor, incognito: incognito) },
      voiceSearch: { [weak self] in self?.searchByVoice(from: anchor, incognito: incognito) }
    )
  }

  public func tapPlus(_ action: () -> Void) {
    guard voiceHold.takeTap() else { return }
    action()
  }

  public func holdPlus(_ signal: HoldSignal, anchor: SearchAnchorID, incognito: Bool) {
    switch signal {
    case .touchDown:
      voiceHold.touchDown()
      haptics.prepare(.thresholdArm, .selection, .thresholdDisarm, .commit)
    case .began(let point):
      guard shell.search == nil, speaksOnHold else { return }
      haptics.play(.thresholdArm)
      voiceHold.begin(at: point)
      send(.openSearch(SearchSession(anchor: anchor, incognito: incognito, voice: .hold)))
    case .moved(let point):
      voiceHold.move(to: point)
    case .ended:
      voiceHold.send(.lifted)
    case .cancelled:
      voiceHold.send(.interrupted)
    }
  }

  public func searchByVoice(from anchor: SearchAnchorID?, incognito: Bool) {
    guard shell.search == nil else { return }
    send(.openSearch(SearchSession(anchor: anchor, incognito: incognito, voice: .handsFree)))
  }

  public func requestPlusMenu(from anchor: SearchAnchorID?) {
    guard let anchor else { return }
    plusMenuRequest = PlusMenuRequest(anchor: anchor, serial: (plusMenuRequest?.serial ?? 0) + 1)
  }
}
