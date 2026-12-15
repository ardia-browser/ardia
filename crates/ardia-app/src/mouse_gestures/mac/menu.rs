use std::cell::Cell;
use std::f64::consts::{FRAC_PI_2, PI};

use ardia_ui::i18n::t;
use block2::RcBlock;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, NSObject};
use objc2::{AnyThread, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{
    NSAppearanceCustomization, NSBackingStoreType, NSBezierPath, NSColor, NSFont, NSGradient,
    NSGradientDrawingOptions, NSImage, NSImageSymbolConfiguration, NSImageView, NSPanel,
    NSResponder, NSTextAlignment, NSTextField, NSView, NSVisualEffectBlendingMode,
    NSVisualEffectMaterial, NSVisualEffectState, NSVisualEffectView, NSWindow,
    NSWindowAnimationBehavior, NSWindowCollectionBehavior, NSWindowOrderingMode, NSWindowStyleMask,
};
use objc2_foundation::{NSArray, NSNumber, NSPoint, NSRect, NSSize, NSString, NSValue};
use objc2_quartz_core::{
    CABasicAnimation, CALayer, CAMediaTiming, CAMediaTimingFunction, CATransaction, CATransform3D,
    NSValueCATransform3DAdditions,
};
use serde_json::{Value, json};

use crate::mouse_gestures::radial::{ACTIONS, CENTER_FRACTION, RadialMenu, SLICE_ANGLE};

const SEMIBOLD: f64 = 0.3;
const SHADOW_MARGIN: f64 = 14.0;

define_class!(
    #[unsafe(super(NSPanel, NSWindow, NSResponder, NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "ArdiaGesturePanel"]
    struct GesturePanel;

    impl GesturePanel {
        #[unsafe(method(canBecomeKeyWindow))]
        fn can_become_key(&self) -> bool { false }

        #[unsafe(method(canBecomeMainWindow))]
        fn can_become_main(&self) -> bool { false }
    }
);

const INNER: f64 = 0.62;
const OUTER: f64 = 0.94;
const MID: f64 = (INNER + OUTER) * 0.5;

fn material(mtm: MainThreadMarker, frame: NSRect) -> Retained<NSView> {
    if let Some(class) = AnyClass::get(c"NSGlassEffectView") {
        let view: Allocated<NSView> = unsafe { msg_send![class, alloc] };
        let glass = NSView::initWithFrame(view, frame);
        let _: () = unsafe { msg_send![&*glass, setCornerRadius: 0.0_f64] };
        return glass;
    }
    let glass = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame);
    glass.setMaterial(NSVisualEffectMaterial::Menu);
    glass.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    glass.setState(NSVisualEffectState::Active);
    Retained::into_super(glass)
}

fn center(radius: f64) -> NSPoint {
    NSPoint::new(radius, radius)
}

fn square(at: NSPoint, radius: f64) -> NSRect {
    NSRect::new(
        NSPoint::new(at.x - radius, at.y - radius),
        NSSize::new(2.0 * radius, 2.0 * radius),
    )
}

fn polar(origin: NSPoint, distance: f64, angle: f64) -> NSPoint {
    NSPoint::new(
        origin.x + distance * angle.cos(),
        origin.y + distance * angle.sin(),
    )
}

fn slice(origin: NSPoint, radius: f64) -> Retained<NSBezierPath> {
    let path = NSBezierPath::bezierPath();
    let arc = |at, radius, start: f64, end: f64| {
        path.appendBezierPathWithArcWithCenter_radius_startAngle_endAngle_clockwise(
            at,
            radius,
            start.to_degrees(),
            end.to_degrees(),
            end < start,
        );
    };
    let low = -SLICE_ANGLE * 0.5;
    let high = low + SLICE_ANGLE;
    let outer = radius * OUTER;
    let corner = radius * 0.09;
    let half_gap = radius * 0.024;
    let inner = radius * INNER;
    let outer_inset = ((half_gap + corner) / (outer - corner)).asin();
    let inner_inset = ((half_gap + corner) / (inner + corner)).asin();
    let outer_start = low + outer_inset;
    let outer_end = high - outer_inset;
    let inner_start = high - inner_inset;
    let inner_end = low + inner_inset;
    arc(origin, outer, outer_start, outer_end);
    arc(
        polar(origin, outer - corner, outer_end),
        corner,
        outer_end,
        high + FRAC_PI_2,
    );
    arc(
        polar(origin, inner + corner, inner_start),
        corner,
        high + FRAC_PI_2,
        inner_start + PI,
    );
    arc(origin, inner, inner_start, inner_end);
    arc(
        polar(origin, inner + corner, inner_end),
        corner,
        inner_end + PI,
        low + PI + FRAC_PI_2,
    );
    arc(
        polar(origin, outer - corner, outer_start),
        corner,
        low - FRAC_PI_2,
        outer_start,
    );
    path.closePath();
    path
}

fn label_shadow(radius: f64, scale: f64) -> Retained<CALayer> {
    let spread = (radius * CENTER_FRACTION).min(78.0);
    let draw = RcBlock::new(move |_: NSRect| {
        let stops =
            [0.58, 0.52, 0.31, 0.08, 0.0].map(|alpha| NSColor::colorWithWhite_alpha(0.0, alpha));
        if let Some(gradient) =
            NSGradient::initWithColors(NSGradient::alloc(), &NSArray::from_retained_slice(&stops))
        {
            gradient.drawFromCenter_radius_toCenter_radius_options(
                center(spread),
                0.0,
                center(spread),
                spread,
                NSGradientDrawingOptions::empty(),
            );
        }
        Bool::YES
    });
    let mut frame = square(center(radius), spread);
    let image = NSImage::imageWithSize_flipped_drawingHandler(frame.size, false, &draw);
    frame.origin.y += spread * 0.24;
    frame.size.height *= 0.76;
    let layer = CALayer::layer();
    layer.setFrame(frame);
    layer.setContentsScale(scale);
    layer.setZPosition(-1.0);
    unsafe { layer.setContents(Some(&image.layerContentsForContentsScale(scale))) };
    layer
}

struct ArcImages {
    mask: Retained<AnyObject>,
    rim: Retained<AnyObject>,
    half: f64,
    scale: f64,
}

impl ArcImages {
    fn new(radius: f64, scale: f64) -> Self {
        let half = (radius * 0.4).ceil();
        let origin = NSPoint::new(half - radius * MID, half);
        let image = |rim: bool| {
            let draw = RcBlock::new(move |_: NSRect| {
                let path = slice(origin, radius);
                if rim {
                    let white = NSColor::whiteColor();
                    if let Some(sheen) = NSGradient::initWithStartingColor_endingColor(
                        NSGradient::alloc(),
                        &white.colorWithAlphaComponent(0.015),
                        &white.colorWithAlphaComponent(0.15),
                    ) {
                        sheen.drawInBezierPath_angle(&path, 0.0);
                    }
                    white.colorWithAlphaComponent(0.44).setStroke();
                    path.setLineWidth(1.5);
                    path.stroke();
                } else {
                    NSColor::blackColor().setFill();
                    path.fill();
                }
                Bool::YES
            });
            NSImage::imageWithSize_flipped_drawingHandler(
                NSSize::new(2.0 * half, 2.0 * half),
                false,
                &draw,
            )
            .layerContentsForContentsScale(scale)
        };
        Self {
            mask: image(false),
            rim: image(true),
            half,
            scale,
        }
    }

    fn layer(&self, image: &AnyObject, angle: f64) -> Retained<CALayer> {
        let layer = CALayer::layer();
        layer.setFrame(square(center(self.half), self.half));
        layer.setContentsScale(self.scale);
        unsafe { layer.setContents(Some(image)) };
        layer.setTransform(CATransform3D::new_rotation(angle, 0.0, 0.0, 1.0));
        layer
    }
}

struct Button {
    rim: Retained<CALayer>,
    angle: f64,
    mask: Retained<CALayer>,
    tint: Retained<CALayer>,
    icon: Retained<NSImageView>,
}

impl Button {
    fn new(
        parent: &NSView,
        menu: RadialMenu,
        index: usize,
        config: &NSImageSymbolConfiguration,
        images: &ArcImages,
    ) -> Option<Self> {
        let mtm = parent.mtm();
        let radius = menu.radius;
        let action = ACTIONS[index];
        let angle = index as f64 * SLICE_ANGLE;
        let at = polar(center(radius), radius * MID, angle);
        let wrapper = NSView::initWithFrame(NSView::alloc(mtm), square(at, images.half));
        wrapper.setWantsLayer(true);
        parent.addSubview(&wrapper);
        let bounds = wrapper.bounds();
        wrapper.addSubview(&material(mtm, bounds));
        let mask = images.layer(&images.mask, angle);
        let layer = wrapper.layer()?;
        unsafe { layer.setMask(Some(&mask)) };
        let tint = CALayer::layer();
        tint.setFrame(bounds);
        let color = if action.command == "closeTab" {
            NSColor::systemRedColor()
        } else {
            NSColor::controlAccentColor()
        };
        tint.setBackgroundColor(Some(&color.CGColor()));
        tint.setOpacity(0.0);
        tint.setZPosition(1.0);
        layer.addSublayer(&tint);
        let rim = images.layer(&images.rim, angle);
        rim.setZPosition(2.0);
        layer.addSublayer(&rim);
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(action.symbol),
            Some(&NSString::from_str(t(action.title))),
        )?;
        let icon = NSImageView::imageViewWithImage(&image, mtm);
        icon.setSymbolConfiguration(Some(config));
        icon.setContentTintColor(Some(&NSColor::labelColor()));
        icon.setFrame(square(at, 16.0));
        if !menu.available(index) {
            icon.setAlphaValue(0.28);
        }
        parent.addSubview(&icon);
        Some(Self {
            mask,
            rim,
            angle,
            tint,
            icon,
        })
    }

    fn select(&self, active: bool) {
        let color = if active {
            NSColor::whiteColor()
        } else {
            NSColor::labelColor()
        };
        self.icon.setContentTintColor(Some(&color));
        self.tint.setOpacity(if active { 0.92 } else { 0.0 });
        let thickness = if active {
            (MID - CENTER_FRACTION) / (MID - INNER)
        } else {
            1.0
        };
        let transform =
            CATransform3D::new_rotation(self.angle, 0.0, 0.0, 1.0).scale(thickness, 1.0, 1.0);
        self.mask.setTransform(transform);
        self.rim.setTransform(transform);
    }
}

pub(super) struct Panel {
    window: Retained<GesturePanel>,
    selected: Cell<Option<usize>>,
    buttons: Vec<Button>,
    label: Retained<NSTextField>,
    layer: Retained<CALayer>,
}

impl Panel {
    pub(super) fn show(parent: &NSWindow, menu: RadialMenu) -> Option<Self> {
        let mtm = parent.mtm();
        let radius = menu.radius;
        let extent = radius + SHADOW_MARGIN;
        let frame = square(NSPoint::new(menu.center.x, menu.center.y), extent);
        let bounds = square(center(extent), extent);
        let window: Retained<GesturePanel> = unsafe {
            msg_send![GesturePanel::alloc(mtm),
                initWithContentRect: frame,
                styleMask: NSWindowStyleMask::NonactivatingPanel,
                backing: NSBackingStoreType::Buffered,
                defer: false
            ]
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setOpaque(false);
        window.setBackgroundColor(Some(&NSColor::clearColor()));
        window.setHasShadow(false);
        window.setIgnoresMouseEvents(true);
        window.setAnimationBehavior(NSWindowAnimationBehavior::None);
        window.setAppearance(Some(&parent.effectiveAppearance()));
        window.setCollectionBehavior(
            NSWindowCollectionBehavior::Transient
                | NSWindowCollectionBehavior::IgnoresCycle
                | NSWindowCollectionBehavior::FullScreenAuxiliary,
        );

        let root = NSView::initWithFrame(NSView::alloc(mtm), bounds);
        root.setWantsLayer(true);
        window.setContentView(Some(&root));
        let content = NSView::initWithFrame(NSView::alloc(mtm), square(center(extent), radius));
        content.setWantsLayer(true);
        root.addSubview(&content);
        let layer = content.layer()?;
        layer.setShadowOpacity(0.32);
        layer.setShadowRadius(4.0);
        layer.setShadowOffset(NSSize::new(0.0, -1.5));
        let scale = parent.backingScaleFactor();
        layer.addSublayer(&label_shadow(radius, scale));
        let images = ArcImages::new(radius, scale);
        let config = NSImageSymbolConfiguration::configurationWithPointSize_weight(
            (radius * 0.16).clamp(12.0, 22.0),
            SEMIBOLD,
        );
        let buttons = (0..ACTIONS.len())
            .map(|index| Button::new(&content, menu, index, &config, &images))
            .collect::<Option<Vec<_>>>()?;
        let label = NSTextField::wrappingLabelWithString(&NSString::from_str(""), mtm);
        label.setFont(Some(&NSFont::systemFontOfSize_weight(
            (radius * 0.12).clamp(10.0, 14.0),
            SEMIBOLD,
        )));
        label.setAlignment(NSTextAlignment::Center);
        label.setMaximumNumberOfLines(2);
        label.setTextColor(Some(&NSColor::whiteColor()));
        label.setWantsLayer(true);
        content.addSubview(&label);
        let shadow = label.layer()?;
        shadow.setShadowOpacity(0.78);
        shadow.setShadowRadius(2.0);
        shadow.setShadowOffset(NSSize::new(0.0, -0.5));
        let panel = Self {
            window,
            selected: Cell::new(None),
            buttons,
            label,
            layer,
        };
        panel.select(menu.selected);
        unsafe { parent.addChildWindow_ordered(&panel.window, NSWindowOrderingMode::Above) };
        panel.transition(true);
        Some(panel)
    }

    pub(super) fn select(&self, selected: Option<usize>) {
        let previous = self.selected.replace(selected);
        CATransaction::begin();
        CATransaction::setDisableActions(crate::system_contrast::reduce_motion());
        CATransaction::setAnimationDuration(0.10);
        CATransaction::setAnimationTimingFunction(Some(
            &CAMediaTimingFunction::functionWithControlPoints(0.16, 1.0, 0.3, 1.0),
        ));
        if let Some(index) = previous {
            self.buttons[index].select(false);
        }
        if let Some(index) = selected {
            self.buttons[index].select(true);
        }
        CATransaction::commit();
        let title = selected.map_or("Cancel", |index| ACTIONS[index].title);
        self.label.setStringValue(&NSString::from_str(t(title)));
        let radius = self.layer.bounds().size.width / 2.0;
        let width = (radius * 1.03).floor();
        let size = self.label.sizeThatFits(NSSize::new(width, radius));
        self.label.setFrame(NSRect::new(
            NSPoint::new(radius - width / 2.0, (radius - size.height / 2.0).round()),
            NSSize::new(width, size.height),
        ));
    }

    pub(super) fn report(&self) -> Value {
        let frame = self.window.frame();
        let extent = frame.size.width / 2.0;
        json!({
            "window": self.window.windowNumber(),
            "parent": self.window.parentWindow().map(|window| window.windowNumber()),
            "radius": self.layer.bounds().size.width / 2.0,
            "center": [frame.origin.x + extent, frame.origin.y + extent],
            "title": self.label.stringValue().to_string(),
            "command": self.selected.get().map(|index| ACTIONS[index].command),
            "canBecomeKey": self.window.canBecomeKeyWindow(),
            "canBecomeMain": self.window.canBecomeMainWindow(),
            "ignoresMouseEvents": self.window.ignoresMouseEvents(),
            "visible": self.window.isVisible(),
        })
    }

    pub(super) fn dismiss(self) {
        self.transition(false);
    }

    fn transition(&self, opening: bool) {
        let reduce = crate::system_contrast::reduce_motion();
        let (duration, easing) = if opening {
            (
                0.14,
                CAMediaTimingFunction::functionWithControlPoints(0.16, 1.0, 0.3, 1.0),
            )
        } else {
            (
                0.10,
                CAMediaTimingFunction::functionWithControlPoints(0.4, 0.0, 1.0, 1.0),
            )
        };
        let animate = |property: &str, from: &NSValue, to: &NSValue| {
            let key = NSString::from_str(property);
            let animation = CABasicAnimation::animationWithKeyPath(Some(&key));
            animation.setTimingFunction(Some(&easing));
            animation.setDuration(duration);
            unsafe {
                animation.setFromValue(Some(from));
                animation.setToValue(Some(to));
            }
            self.layer.addAnimation_forKey(&animation, Some(&key));
        };
        let scale = |factor: f64| {
            let radius = self.layer.bounds().size.width / 2.0;
            let mut transform = CATransform3D::new_scale(factor, factor, 1.0);
            transform.m41 = radius * (1.0 - factor);
            transform.m42 = transform.m41;
            unsafe { NSValue::valueWithCATransform3D(transform) }
        };
        CATransaction::begin();
        CATransaction::setDisableActions(true);
        if opening {
            animate("opacity", &NSNumber::new_f64(0.0), &NSNumber::new_f64(1.0));
            if !reduce {
                animate("transform", &scale(0.82), &scale(1.0));
            }
        } else {
            let window = self.window.clone();
            let complete = RcBlock::new(move || {
                if let Some(parent) = window.parentWindow() {
                    parent.removeChildWindow(&window);
                }
                window.orderOut(None);
            });
            unsafe { CATransaction::setCompletionBlock(Some(&complete)) };
            let current = unsafe { self.layer.presentationLayer() };
            self.layer.setOpacity(0.0);
            let opacity = current
                .as_ref()
                .map_or(0.0, |layer| f64::from(layer.opacity()));
            animate(
                "opacity",
                &NSNumber::new_f64(opacity),
                &NSNumber::new_f64(0.0),
            );
            if !reduce {
                let factor = current.as_ref().map_or(1.0, |layer| layer.transform().m11);
                animate("transform", &scale(factor), &scale(factor * 0.91));
            }
        }
        CATransaction::commit();
    }
}
