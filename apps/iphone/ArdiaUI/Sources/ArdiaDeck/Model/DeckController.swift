import ArdiaDesign
import ArdiaShell
import Observation

@Observable
public final class DeckController {
  public let source: ShellDeckSource
  public let deck: DeckModel
  public let transition: DeckPullTransition
  public let thumbnails: TabThumbnails

  public init(app: AppModel, spaces: [DeckSpace] = [], syncOn: Bool = false, devices: [String] = [], thumbnails: TabThumbnails = TabThumbnails()) {
    let source = ShellDeckSource(model: app, spaces: spaces, syncOn: syncOn, devices: devices)
    self.source = source
    deck = DeckModel(source: source, app: app)
    transition = DeckPullTransition()
    self.thumbnails = thumbnails
    if let look = spaces.first?.look { app.spaceLook = look }
  }
}
