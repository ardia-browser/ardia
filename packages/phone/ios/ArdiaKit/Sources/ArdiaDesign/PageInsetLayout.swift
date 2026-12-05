import CoreGraphics
import Foundation

public struct PageEdgeInsets: Equatable, Sendable {
  public var top: CGFloat
  public var left: CGFloat
  public var bottom: CGFloat
  public var right: CGFloat

  public static let zero = PageEdgeInsets(top: 0, left: 0, bottom: 0, right: 0)

  public init(top: CGFloat = 0, left: CGFloat = 0, bottom: CGFloat = 0, right: CGFloat = 0) {
    self.top = top
    self.left = left
    self.bottom = bottom
    self.right = right
  }
}

public struct PageInsetPlan: Equatable, Sendable {
  public var activePin: Bool
  public var obscuredInsets: PageEdgeInsets
  public var contentInset: PageEdgeInsets
  public var preservesOffset: Bool
  public var allowsTopAnchorSnap: Bool

  public init(
    activePin: Bool,
    obscuredInsets: PageEdgeInsets,
    contentInset: PageEdgeInsets,
    preservesOffset: Bool,
    allowsTopAnchorSnap: Bool
  ) {
    self.activePin = activePin
    self.obscuredInsets = obscuredInsets
    self.contentInset = contentInset
    self.preservesOffset = preservesOffset
    self.allowsTopAnchorSnap = allowsTopAnchorSnap
  }
}

public enum PageInsetLayout {
  public static func plan(
    pinsSafeArea: Bool,
    inWindow: Bool,
    isTransformed: Bool,
    wasPinned: Bool,
    obscuresSafeTop: Bool,
    safeAreaTop: CGFloat,
    obscuredTop: CGFloat,
    obscuredBottom: CGFloat,
    topClearance: CGFloat,
    heldSafeArea: PageEdgeInsets,
    isInteracting: Bool,
    isEditing: Bool,
    isRefreshing: Bool
  ) -> PageInsetPlan {
    let activePin = pinsSafeArea && inWindow && isTransformed && !isEditing
    let topObscured = (obscuresSafeTop ? (activePin ? heldSafeArea.top : safeAreaTop) : obscuredTop) + topClearance
    let obscured = PageEdgeInsets(
      top: topObscured,
      left: activePin ? heldSafeArea.left : 0,
      bottom: obscuredBottom,
      right: activePin ? heldSafeArea.right : 0
    )
    let contentInset: PageEdgeInsets
    if activePin {
      contentInset = PageEdgeInsets(
        top: topClearance + heldSafeArea.top,
        left: heldSafeArea.left,
        bottom: max(heldSafeArea.bottom, obscuredBottom),
        right: 0
      )
    } else {
      contentInset = PageEdgeInsets(top: topClearance, left: 0, bottom: 0, right: 0)
    }
    let transitioning = activePin != wasPinned
    let preservesOffset = transitioning && !isInteracting && !isEditing && !isRefreshing
    let allowsTopAnchorSnap = !activePin && !wasPinned && !isInteracting && !isEditing && !isRefreshing
    return PageInsetPlan(
      activePin: activePin,
      obscuredInsets: obscured,
      contentInset: contentInset,
      preservesOffset: preservesOffset,
      allowsTopAnchorSnap: allowsTopAnchorSnap
    )
  }
}
