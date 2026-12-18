import SwiftUI

public struct PageTabFace: View {
  let face: TabFace

  public init(title: String, host: String, pageURL: String) {
    face = TabFace(title: title, host: host, pageURL: pageURL)
  }

  public var body: some View {
    GeometryReader { proxy in
      let ratio = TabFace.cardWidthRatio
      face
        .frame(width: proxy.size.width * ratio, height: proxy.size.height * ratio)
        .scaleEffect(1 / ratio, anchor: .topLeading)
    }
    .background(TabFace.fill)
  }
}
