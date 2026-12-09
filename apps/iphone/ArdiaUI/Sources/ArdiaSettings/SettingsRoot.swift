import ArdiaDesign
import ArdiaShell
import SwiftUI

public struct SettingsRoot: View {
  let route: SheetRoute

  public init(route: SheetRoute) {
    self.route = route
  }

  public var body: some View {
    PlaceholderSheet(route: route)
  }
}
