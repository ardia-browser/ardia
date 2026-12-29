use gpui::{Bounds, point, size};
use state::TabId;
use state::settings::FolderStyle;
use theme::layout::sidebar;

use super::*;
use crate::sidebar::{drag, drag_motion, live_folders, row_look};

#[cfg(test)]
thread_local! {
    pub(crate) static BRANCH_ENDS: std::cell::RefCell<Vec<(gpui::Pixels, f32)>> =
        const { std::cell::RefCell::new(Vec::new()) };
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Branches {
    color: Hsla,
    trunk: f32,
    stub_top: f32,
}

#[derive(Clone, Debug, PartialEq)]
struct End {
    y: f32,
    opacity: f32,
    row: Option<TabId>,
    center: f32,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Joints {
    ends: Vec<End>,
    trunk: Vec<(f32, f32)>,
}

pub(super) fn row_of(entry: &Entry) -> TabId {
    match entry {
        Entry::Tab { tab, .. } => tab.id.clone(),
        Entry::Split { split, .. } => drag::split_row_key(split.id.as_str()),
        Entry::Group { group, .. } => drag_motion::group_row_key(&group.id),
    }
}

fn lifted(window: &str, row: &TabId) -> bool {
    match drag::folded_group_id(row) {
        Some(group) => drag_motion::group_room(window, &GroupId::new(group)).is_some(),
        None => drag_motion::row_room(window, row).is_some_and(|room| room.hidden),
    }
}

pub(super) fn any_in_place(window: &str, members: &[FoldMember]) -> bool {
    if !drag_motion::busy(window) {
        return !members.is_empty();
    }
    members
        .iter()
        .any(|member| member.row.as_ref().is_some_and(|row| !lifted(window, row)))
}

fn trunk(c: &Chrome) -> f32 {
    sidebar::ROW_CONTENT_LEFT + row_look::icon_size(c) / 2.0
}

pub(super) fn member_sides(c: &Chrome) -> (f32, f32) {
    if row_look::quiet(c) {
        (trunk(c) + sidebar::BRANCH_INDENT, sidebar::GROUP_INSET)
    } else {
        MEMBER_SIDES
    }
}

pub(super) fn surface(c: &Chrome, group: &TabGroup) -> (Hsla, Hsla, bool) {
    let (fill, stroke, at_rest) = group_surface(group.color, (c.p.group_box, c.p.group_stroke));
    (fill, stroke, at_rest && !row_look::quiet(c))
}

fn toned(c: &Chrome, color: Option<GroupColor>, strength: f32) -> Hsla {
    let theme = &c.look.theme;
    let stroke = folder_art::cached_palette(
        group_tint(color),
        c.look.dark,
        theme.power_up_hue(),
        FolderStyle::Neutral,
        &theme.window_tint,
    )
    .stroke;
    let strength = shown_strength(c.look.high_contrast, strength);
    hsla(softened(stroke, theme.window_tint, strength))
}

fn shown_strength(high_contrast: bool, strength: f32) -> f32 {
    if high_contrast { 1.0 } else { strength }
}

fn softened(color: RgbaColor, under: [RgbaColor; 2], strength: f32) -> RgbaColor {
    under[0]
        .opaque()
        .mix(under[1].opaque(), 0.5)
        .mix(color.opaque(), strength)
}

pub(super) fn of(c: &Chrome, group: &TabGroup) -> Option<Branches> {
    row_look::quiet(c).then(|| {
        let marker = if has_own_icon(group.icon.as_deref()) {
            row_look::icon_size(c)
        } else {
            c.points(sidebar::BRANCH_DOT)
        };
        Branches {
            color: toned(c, group.color, opacity::TINT_HOVER),
            trunk: trunk(c),
            stub_top: (sidebar::row_height() + marker) / 2.0 + sidebar::BRANCH_CLEARANCE,
        }
    })
}

pub(super) fn marker(c: &Chrome, group: &TabGroup, open: bool) -> AnyElement {
    let side = row_look::icon_size(c);
    if let Some(icon) = group.icon.as_deref().filter(|i| has_own_icon(Some(i))) {
        let favicon = c.resolve_favicon(favicon_of("", None, Some(icon), ""), &c.window.profile_id);
        return crate::primitives::favicon::render_favicon(&favicon, side, c.p);
    }
    let color = toned(c, group.color, opacity::MUTED);
    dot(side, c.points(sidebar::BRANCH_DOT), color, open)
}

pub(super) fn ghost_art(c: &Chrome, group: &TabGroup) -> drag::GhostArt {
    drag::GhostArt::Dot {
        side: c.look.icon_points(sidebar::ROW_FAVICON),
        dot: c.points(sidebar::BRANCH_DOT),
        color: toned(c, group.color, opacity::MUTED),
    }
}

pub(crate) fn dot(side: f32, dot: f32, color: Hsla, open: bool) -> AnyElement {
    div()
        .flex_none()
        .size(px(side))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .debug_selector(move || if open { "group-dot" } else { "group-ring" }.into())
                .size(px(dot))
                .rounded_full()
                .map(|this| {
                    if open {
                        this.bg(color)
                    } else {
                        this.border(px(sidebar::BRANCH_STROKE)).border_color(color)
                    }
                }),
        )
        .into_any_element()
}

pub(super) fn header_end(
    c: &Chrome,
    group: &TabGroup,
    label: Option<AnyElement>,
    over: Option<AnyElement>,
) -> AnyElement {
    let count = label.as_ref().and_then(|_| closed_count(c, group));
    let stays = count.is_some() && over.is_none();
    let rest = label.map(|label| {
        div()
            .flex()
            .items_center()
            .child(label)
            .children(count)
            .into_any_element()
    });
    if stays {
        return div()
            .flex_none()
            .min_w(px(live_folders::SLOT))
            .h_full()
            .flex()
            .items_center()
            .justify_end()
            .children(rest)
            .into_any_element();
    }
    live_folders::HoverSwap {
        key: header_hover_key(group.id.as_str()),
        rest,
        over,
    }
    .into_any_element()
}

fn closed_count(c: &Chrome, group: &TabGroup) -> Option<AnyElement> {
    (row_look::quiet(c) && group.collapsed).then(|| {
        div()
            .debug_selector(|| "group-count".into())
            .pr(px(theme::tokens::space::XS))
            .text_size(px(c.points(type_size::caption())))
            .text_color(row_look::title_color(c, false))
            .child(SharedString::from(group.tab_ids.len().to_string()))
            .into_any_element()
    })
}

pub(super) fn joints(
    members: &[FoldMember],
    joins: &[f32],
    steps: &[f32],
    shares: &[f32],
    open: f32,
) -> Joints {
    let row = sidebar::row_height();
    let mut top = 0.0;
    let mut ends = Vec::with_capacity(members.len());
    let mut holds = Vec::with_capacity(members.len());
    for (((member, joins), step), share) in members.iter().zip(joins).zip(steps).zip(shares) {
        let key = member.row.as_ref();
        let heads_a_group = key.is_some_and(|key| drag::folded_group_id(key).is_some());
        let (border, height) = if heads_a_group {
            (sidebar::GROUP_BORDER, member.height.max(row))
        } else {
            (0.0, member.height)
        };
        let center = border + (height * share).clamp(0.0, row) / 2.0;
        let y = top + center;
        top += step;
        if *joins <= 0.0 {
            continue;
        }
        ends.push(End {
            y,
            opacity: joins * share,
            row: member.row.clone(),
            center,
        });
        let shown = if member.kept { 1.0 } else { share.min(open) };
        holds.push((y, member.kept, joins * shown));
    }
    let mut trunk: Vec<(f32, f32)> = Vec::new();
    let (mut kept, mut fading) = (0.0_f32, 0.0_f32);
    for (y, is_kept, strength) in holds.into_iter().rev() {
        let strongest = if is_kept { &mut kept } else { &mut fading };
        *strongest = strongest.max(strength);
        let strength = (kept + fading).min(1.0);
        if strength > trunk.last().map_or(0.0, |(_, below)| *below) {
            trunk.push((y, strength));
        }
    }
    trunk.reverse();
    Joints { ends, trunk }
}

impl Joints {
    fn follow(
        &mut self,
        lifted: impl Fn(&TabId) -> bool,
        drawn_top: impl Fn(&TabId) -> Option<f32>,
    ) {
        self.ends
            .retain(|end| !end.row.as_ref().is_some_and(&lifted));
        for end in &mut self.ends {
            if let Some(top) = end.row.as_ref().and_then(&drawn_top) {
                end.y = top + end.center;
            }
        }
        let last = self.ends.iter().map(|end| end.y).reduce(f32::max);
        self.trunk = last.map(|y| (y, 1.0)).into_iter().collect();
    }
}

impl Branches {
    pub(super) fn stub(self, pad_y: f32, opacity: f32) -> AnyElement {
        let top = pad_y + self.stub_top;
        let end = sidebar::row_height() - self.stub_top + sidebar::BRANCH_RADIUS;
        let stub = Joints {
            ends: Vec::new(),
            trunk: vec![(end, 1.0)],
        };
        self.canvas(stub, 0.0, None)
            .top(px(top))
            .h(px(sidebar::row_height() - self.stub_top))
            .opacity(opacity)
            .into_any_element()
    }

    pub(super) fn over(
        self,
        window: &str,
        members: &[FoldMember],
        glide: Option<(&[f32], f32)>,
        pad_top: f32,
        pitch: impl Fn(&FoldMember, f32) -> f32,
    ) -> AnyElement {
        let whole = vec![1.0; members.len()];
        let (shares, open) = glide.unwrap_or((&whole, 1.0));
        let steps: Vec<f32> = members
            .iter()
            .zip(shares)
            .map(|(member, share)| pitch(member, *share))
            .collect();
        let joins: Vec<f32> = members.iter().map(|member| member.joins).collect();
        let joints = joints(members, &joins, &steps, shares, open);
        let follows = glide.is_none().then(|| window.to_owned());
        div()
            .absolute()
            .inset_0()
            .debug_selector(|| "group-branches".into())
            .child(self.canvas(joints, pad_top, follows).top_0().h_full())
            .into_any_element()
    }

    pub(super) fn nested(
        self,
        left: f32,
        tops: &[f32],
        members: &[FoldMember],
        joins: &[f32],
        shares: &[f32],
        open: f32,
    ) -> Option<AnyElement> {
        let (top, bottom) = (*tops.first()?, *tops.last()?);
        let steps: Vec<f32> = tops.windows(2).map(|pair| pair[1] - pair[0]).collect();
        let mut joints = joints(members, joins, &steps, shares, open);
        for (_, strength) in &mut joints.trunk {
            *strength = strength.min(open);
        }
        let head = (sidebar::GROUP_BORDER + self.stub_top).min(*steps.first()?);
        (!joints.ends.is_empty()).then(|| {
            self.canvas(joints, -head, None)
                .left(px(left))
                .top(px(top + head))
                .h(px(bottom - top - head))
                .into_any_element()
        })
    }

    fn canvas(self, mut joints: Joints, pad_top: f32, follows: Option<String>) -> gpui::Div {
        let Branches { color, trunk, .. } = self;
        let paint = move |bounds: Bounds<gpui::Pixels>, (), window: &mut Window, _: &mut App| {
            if let Some(key) = &follows {
                let dragging = drag_motion::busy(key);
                joints.follow(
                    |row| dragging && lifted(key, row),
                    |row| {
                        let top = list_motion::row_drawn_top(key, row)?;
                        let top = gpui::Pixels::from(top) - bounds.top();
                        Some(crate::scale::points(top) - pad_top)
                    },
                );
            }
            let device = crate::scale::current() * window.scale_factor();
            let stroke = ((sidebar::BRANCH_STROKE * device).floor().max(1.0)) / device;
            let left = snap_to_device(trunk - stroke / 2.0, device);
            let at = |x: f32, y: f32| bounds.origin + point(px(x), px(y));
            let trunk_to = |end: f32| {
                snap_to_device((pad_top + end - sidebar::BRANCH_RADIUS).max(0.0), device)
            };
            let mut from = 0.0;
            for (end, opacity) in &joints.trunk {
                let to = trunk_to(*end);
                if to > from {
                    window.paint_quad(gpui::fill(
                        Bounds::new(at(left, from), size(px(stroke), px(to - from))),
                        color.opacity(*opacity),
                    ));
                    from = to;
                }
            }
            let shown = window.content_mask().bounds;
            let center = left + stroke / 2.0;
            for End { y, opacity, .. } in &joints.ends {
                let end = snap_to_device(pad_top + y - stroke / 2.0, device) + stroke / 2.0;
                let start = (end - sidebar::BRANCH_RADIUS).max(0.0);
                let reach = Bounds::from_corners(
                    at(left, start),
                    at(center + sidebar::BRANCH_REACH, end + stroke),
                );
                if *opacity <= 0.0 || !reach.intersects(&shown) {
                    continue;
                }
                let mut elbow = gpui::PathBuilder::stroke(px(stroke));
                elbow.move_to(at(center, (start - stroke).max(0.0)));
                elbow.line_to(at(center, start));
                elbow.curve_to(at(center + sidebar::BRANCH_REACH, end), at(center, end));
                if let Ok(elbow) = elbow.build() {
                    #[cfg(test)]
                    BRANCH_ENDS.with_borrow_mut(|ends| ends.push((at(0.0, end).y, *opacity)));
                    window.paint_path(elbow, color.opacity(*opacity));
                }
            }
        };
        div()
            .absolute()
            .left_0()
            .right_0()
            .child(gpui::canvas(|_, _, _| (), paint).size_full())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn member(height: f32, kept: bool, joins: f32) -> FoldMember {
        FoldMember {
            element: div().into_any_element(),
            height,
            kept,
            joins,
            row: None,
        }
    }

    fn group(height: f32) -> FoldMember {
        FoldMember {
            row: Some(drag_motion::group_row_key(&GroupId::new("nested"))),
            ..member(height, false, 1.0)
        }
    }

    fn joined(members: &[FoldMember], steps: &[f32], shares: &[f32], open: f32) -> Joints {
        let joins: Vec<f32> = members.iter().map(|member| member.joins).collect();
        joints(members, &joins, steps, shares, open)
    }

    fn places(found: &Joints) -> Vec<(f32, f32)> {
        found.ends.iter().map(|end| (end.y, end.opacity)).collect()
    }

    #[test]
    fn a_branch_meets_the_middle_of_every_row_and_the_trunk_stops_at_the_last() {
        let row = sidebar::row_height();
        let step = row + sidebar::row_gap();
        let nested = row * 3.0;
        let rows = [
            member(row, false, 1.0),
            group(nested),
            member(row, false, 1.0),
        ];
        let steps = [step, nested + sidebar::row_gap(), step];
        let found = joined(&rows, &steps, &[1.0; 3], 1.0);
        let last = step + nested + sidebar::row_gap() + row / 2.0;
        assert_eq!(
            places(&found),
            vec![
                (row / 2.0, 1.0),
                (step + sidebar::GROUP_BORDER + row / 2.0, 1.0),
                (last, 1.0)
            ]
        );
        assert_eq!(found.trunk, vec![(last, 1.0)]);
    }

    #[test]
    fn a_softened_color_is_solid_and_high_contrast_keeps_it_full() {
        let under = [RgbaColor::hex(0xE8D0D4), RgbaColor::hex(0xECDCE0)];
        let blue = RgbaColor::hex(0x2B6BD6);
        let line = softened(blue, under, opacity::TINT_HOVER);
        let dot = softened(blue, under, opacity::MUTED);
        assert_eq!((line.a, dot.a), (1.0, 1.0));
        assert_eq!(
            softened(blue, under, shown_strength(true, opacity::MUTED)),
            blue
        );
        assert!(blue.r < dot.r && dot.r < line.r && line.r < under[0].r);
    }

    #[test]
    fn a_folding_trunk_stays_solid_to_the_kept_row_and_fades_with_the_branches_below_it() {
        let row = sidebar::row_height();
        let gap = sidebar::row_gap();
        let rows = || [member(row, true, 1.0), member(row, false, 1.0)];
        for open in [1.0, 0.75, 0.5, 0.25, 0.0] {
            let steps = [row + gap, (row + gap) * open];
            let found = joined(&rows(), &steps, &[1.0, open], open);
            assert_eq!(found.ends[1].opacity, open);
            let kept = (row / 2.0, 1.0);
            let last = (found.ends[1].y, open);
            let trunk = match open {
                1.0 => vec![last],
                0.0 => vec![kept],
                _ => vec![kept, last],
            };
            assert_eq!(found.trunk, trunk, "the trunk at {open}");
        }
    }

    #[test]
    fn a_trunk_reaches_a_kept_nested_row_only_as_far_as_the_row_joins_it() {
        let row = sidebar::row_height();
        for open in [1.0, 0.75, 0.25, 0.0] {
            let rows = [group(row), member(row, true, 1.0 - open)];
            let found = joined(&rows, &[row * open, row], &[open, 1.0], open);
            let strength = |y: f32| {
                let below = found.trunk.iter().find(|(end, _)| *end >= y);
                below.map_or(0.0, |(_, strength)| *strength)
            };
            assert_eq!(strength(row * open + row / 2.0), 1.0 - open);
            assert_eq!(strength(0.0), 1.0, "above the nested header at {open}");
        }
    }

    #[test]
    fn a_branch_meets_the_middle_of_a_nested_header_listed_apart_from_its_tabs() {
        let row = sidebar::row_height();
        let height = sidebar::GROUP_BORDER + row - sidebar::row_gap();
        let found = joined(&[group(height)], &[row], &[1.0], 1.0);
        assert_eq!(
            places(&found),
            vec![(sidebar::GROUP_BORDER + row / 2.0, 1.0)]
        );
    }

    #[test]
    fn branches_follow_drawn_rows_and_the_trunk_ends_at_the_last_one_in_place() {
        let row = sidebar::row_height();
        let rows = ["a", "b", "c"].map(|id| FoldMember {
            row: Some(TabId::from(id)),
            ..member(row, false, 1.0)
        });
        let mut found = joined(&rows, &[row; 3], &[1.0; 3], 1.0);
        found.follow(
            |id| id.as_str() == "c",
            |id| (id.as_str() == "b").then_some(100.0),
        );
        let last = 100.0 + row / 2.0;
        assert_eq!(places(&found), vec![(row / 2.0, 1.0), (last, 1.0)]);
        assert_eq!(found.trunk, vec![(last, 1.0)]);
        found.follow(|_| true, |_| None);
        assert_eq!(found, Joints::default());
    }

    #[test]
    fn spacers_and_rows_of_an_open_nested_group_never_hold_the_trunk() {
        let row = sidebar::row_height();
        let rows = [
            member(row, false, 1.0),
            member(row, false, 0.0),
            member(1.0, false, 0.0),
        ];
        let found = joined(&rows, &[row, row, 1.0], &[1.0; 3], 1.0);
        assert_eq!(found.ends.len(), 1);
        assert_eq!(found.trunk, vec![(row / 2.0, 1.0)]);
    }
}
