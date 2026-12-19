use super::*;

pub(crate) fn card_surface(
    this: gpui::Stateful<gpui::Div>,
    c: &Chrome,
    card: Rect,
) -> gpui::Stateful<gpui::Div> {
    match empty_space_wash(c) {
        Some(wash) => this.bg(wash),
        None => crate::content::split_view::card_fill(this, c, card, c.p.card),
    }
}

pub(crate) fn with_card_shadow(c: &Chrome, card: Rect, card_view: impl IntoElement) -> AnyElement {
    match whole_card_shadows(c).filter(|_| !shows_empty_space(c)) {
        Some(shadows) => div()
            .absolute()
            .inset_0()
            .child(card_shadow(
                "content-card-shadow".into(),
                card,
                c.layout.frame.radius,
                shadows,
            ))
            .child(card_view)
            .into_any_element(),
        None => card_view.into_any_element(),
    }
}

pub const EMPTY_SPACE_PART: &str = "emptyCard";

pub const EMPTY_SPACE_WASH_LIGHT: f32 = 0.2;

pub const EMPTY_SPACE_WASH_DARK: f32 = 0.05;

pub fn shows_empty_space(c: &Chrome) -> bool {
    ardia_theme::theme_look::hides(EMPTY_SPACE_PART)
        && !crate::library::open(c.window.id.as_str())
        && c.ui.library.morph.lead <= 0.0
        && c.active.is_none_or(|tab| c.state.is_empty_card_tab(tab))
}

fn empty_space_wash(c: &Chrome) -> Option<gpui::Hsla> {
    shows_empty_space(c).then(|| {
        gpui::white().opacity(if c.p.dark {
            EMPTY_SPACE_WASH_DARK
        } else {
            EMPTY_SPACE_WASH_LIGHT
        })
    })
}

fn whole_card_shadows(c: &Chrome) -> Option<Rc<[BoxShadow]>> {
    let split = c
        .active
        .is_some_and(|tab| c.state.split_of(tab.id.as_str()).is_some());
    if split { None } else { page_card_shadows(c) }
}

#[derive(Clone, Copy, PartialEq)]
pub(super) struct ShadowRoles {
    pub(super) color: ardia_theme::RgbaColor,
    pub(super) blur: f32,
    pub(super) y: f32,
}

impl ShadowRoles {
    pub(super) fn of(roles: &ardia_theme::ColorRoles) -> Option<Self> {
        let shown = ShadowRoles {
            color: roles.page_card_shadow,
            blur: roles.page_card_shadow_blur,
            y: roles.page_card_shadow_y,
        };
        let visible = shown.color.a > 0.0 && shown.blur > 0.0 && shown.y.is_finite();
        visible.then_some(shown)
    }

    fn shadows(self) -> Rc<[BoxShadow]> {
        Rc::new([BoxShadow {
            color: crate::primitives::theme_bridge::hsla(self.color),
            offset: gpui::point(gpui::px(0.0), crate::scale::px(self.y)),
            blur_radius: crate::scale::px(self.blur),
            spread_radius: gpui::px(0.0),
            inset: false,
        }])
    }
}

const SHADOW_CACHE_SLOTS: usize = 4;

type CachedShadows = (ShadowRoles, u32, Rc<[BoxShadow]>);

thread_local! {
    static PAGE_CARD_SHADOWS: RefCell<smallvec::SmallVec<[CachedShadows; SHADOW_CACHE_SLOTS]>> =
        RefCell::new(smallvec::SmallVec::new());
}

pub(super) fn cached_shadows(roles: ShadowRoles) -> Rc<[BoxShadow]> {
    let scale = crate::scale::current().to_bits();
    PAGE_CARD_SHADOWS.with(|cache| {
        let mut cache = cache.borrow_mut();
        if let Some((_, _, shadows)) = cache
            .iter()
            .find(|(key, at, _)| *key == roles && *at == scale)
        {
            return Rc::clone(shadows);
        }
        let shadows = roles.shadows();
        if cache.len() == SHADOW_CACHE_SLOTS {
            cache.remove(0);
        }
        cache.push((roles, scale, Rc::clone(&shadows)));
        shadows
    })
}

pub(crate) fn page_card_shadows(c: &Chrome) -> Option<Rc<[BoxShadow]>> {
    if c.layout.frame.inset <= 0.0 {
        return None;
    }
    ShadowRoles::of(&c.look.theme.roles).map(cached_shadows)
}

pub(crate) fn card_shadow(
    selector: gpui::SharedString,
    rect: Rect,
    radius: f32,
    shadows: Rc<[BoxShadow]>,
) -> gpui::Div {
    let corner = px(radius);
    div()
        .debug_selector(move || selector.to_string())
        .absolute()
        .left(px(rect.x))
        .top(px(rect.y))
        .w(px(rect.w))
        .h(px(rect.h))
        .child(
            gpui::canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    crate::primitives::outer_glow::paint_outer_glow(
                        window, bounds, corner, &shadows,
                    )
                },
            )
            .size_full(),
        )
}
