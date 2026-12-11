#if canImport(UIKit)
import ArdiaDesign
import SwiftUI
import UIKit

enum SwipeLanding {
  case page(UIImage?)
  case start(look: SpaceLook, incognito: Bool)
}

final class SwipeLandingView: UIView {
  private let image = UIImageView()
  private let gradient = CAGradientLayer()
  private let icon = UIImageView()

  override init(frame: CGRect) {
    super.init(frame: frame)
    isUserInteractionEnabled = false
    backgroundColor = .systemBackground
    layer.addSublayer(gradient)
    image.contentMode = .scaleAspectFill
    image.clipsToBounds = true
    addSubview(image)
    icon.image = UIImage(named: "StartAppIcon")
    icon.backgroundColor = UIColor(StartIconMetrics.fill)
    icon.contentMode = .scaleAspectFill
    icon.clipsToBounds = true
    icon.layer.cornerCurve = .continuous
    icon.layer.cornerRadius = StartIconMetrics.corner
    addSubview(icon)
  }

  @available(*, unavailable)
  required init?(coder: NSCoder) { nil }

  func show(_ landing: SwipeLanding) {
    switch landing {
    case .page(let snapshot):
      image.image = snapshot
      image.isHidden = snapshot == nil
      gradient.isHidden = true
      icon.isHidden = true
    case .start(let look, let incognito):
      let dark = traitCollection.userInterfaceStyle == .dark
      gradient.colors = SpaceInk.startGradient(for: look, dark: dark, incognito: incognito).map {
        UIColor(red: $0.red, green: $0.green, blue: $0.blue, alpha: 1).cgColor
      }
      image.isHidden = true
      gradient.isHidden = false
      icon.isHidden = false
    }
    setNeedsLayout()
  }

  override func layoutSubviews() {
    super.layoutSubviews()
    CATransaction.begin()
    CATransaction.setDisableActions(true)
    gradient.frame = bounds
    let points = SpaceInk.diagonalPoints(for: bounds.size)
    gradient.startPoint = CGPoint(x: points.start.x, y: points.start.y)
    gradient.endPoint = CGPoint(x: points.end.x, y: points.end.y)
    CATransaction.commit()
    image.frame = bounds
    let barTop = BarInsets(screen: bounds.size).barTopFromBottom
    icon.bounds = CGRect(x: 0, y: 0, width: StartIconMetrics.side, height: StartIconMetrics.side)
    icon.center = CGPoint(x: bounds.midX, y: (bounds.height - barTop) / 2)
  }
}
#endif
