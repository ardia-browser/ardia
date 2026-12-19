use super::*;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct HandleHover {
    pub hovered: bool,
    pub from: f32,
    pub turn: u32,
    pub animate: bool,
}

impl HandleHover {
    pub fn target(&self) -> f32 {
        if self.hovered {
            HANDLE_HOVER_OPACITY
        } else {
            0.0
        }
    }

    pub fn turned(self, hovered: bool, animate: bool) -> HandleHover {
        if hovered == self.hovered {
            return self;
        }
        HandleHover {
            hovered,
            from: self.target(),
            turn: self.turn.wrapping_add(1),
            animate,
        }
    }

    pub fn opacity_at(&self, progress: f32) -> f32 {
        let t = progress.clamp(0.0, 1.0);
        self.from + (self.target() - self.from) * t
    }
}

thread_local! {
    static HANDLE_HOVERS: std::cell::RefCell<Vec<(SplitId, usize, HandleHover)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

pub(super) fn handle_hover(split: &SplitId, key: usize) -> HandleHover {
    HANDLE_HOVERS.with_borrow(|hovers| {
        hovers
            .iter()
            .find(|(id, k, _)| id == split && *k == key)
            .map(|(_, _, hover)| *hover)
            .unwrap_or_default()
    })
}

pub(super) fn note_handle_hover(split: &SplitId, key: usize, hovered: bool, animate: bool) {
    HANDLE_HOVERS.with_borrow_mut(|hovers| {
        match hovers
            .iter_mut()
            .find(|(id, k, _)| id == split && *k == key)
        {
            Some((_, _, hover)) => *hover = hover.turned(hovered, animate),
            None if hovered => hovers.push((
                split.clone(),
                key,
                HandleHover::default().turned(true, animate),
            )),
            None => {}
        }
    });
}

pub(super) fn handle_mark(
    key: usize,
    vertical: bool,
    mark: Hsla,
    group: SharedString,
    fade: Option<(Duration, HandleHover)>,
) -> AnyElement {
    let base = div()
        .id(("split-handle-mark", key))
        .w(px(if vertical {
            HANDLE_THICKNESS
        } else {
            HANDLE_LENGTH
        }))
        .h(px(if vertical {
            HANDLE_LENGTH
        } else {
            HANDLE_THICKNESS
        }))
        .rounded_full()
        .bg(mark);
    let Some((fade, hover)) = fade else {
        return base
            .opacity(0.0)
            .group_hover(group.clone(), |style| style.opacity(HANDLE_HOVER_OPACITY))
            .group_active(group, |style| style.opacity(HANDLE_DRAG_OPACITY))
            .into_any_element();
    };
    let base = base.group_active(group, |style| style.opacity(HANDLE_DRAG_OPACITY));
    if !hover.animate || fade.is_zero() {
        return base.opacity(hover.target()).into_any_element();
    }
    gpui::AnimationExt::with_animation(
        base,
        gpui::ElementId::NamedInteger(
            "split-handle-fade".into(),
            ((key as u64) << 32) | u64::from(hover.turn),
        ),
        gpui::Animation::new(fade),
        move |this, progress| this.opacity(hover.opacity_at(progress)),
    )
    .into_any_element()
}
