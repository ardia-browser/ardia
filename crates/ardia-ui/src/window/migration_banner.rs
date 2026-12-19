use gpui::{AnyElement, FontWeight, Hsla, IntoElement, ParentElement, Styled, div, prelude::*};

use crate::msg::Msg;
use crate::primitives::a11y::{Accessible, Role};
use crate::scale::px;
use crate::window::chrome::Chrome;
use crate::window::layout::{ChromeLayout, Rect};
use ardia_theme::theme_look::MigrationBanner;

pub const MIGRATION_BANNER_HEIGHT: f32 = 80.0;
pub const LEARN_MORE_URL: &str = "https://ardia.dev/docs";
const SIDE_INSET: f32 = 27.5;
const TRAILING_INSET: f32 = 25.0;
const BADGE_WIDTH: f32 = 43.0;
const BADGE_HEIGHT: f32 = 33.0;
const BADGE_RADIUS: f32 = 6.5;
const BADGE_TOP: f32 = 14.0;
const TEXT_GAP: f32 = 28.0;
const TEXT_TOP: f32 = 22.9;
const UNIT_TOP: f32 = 6.8;
const LINE_GAP: f32 = 3.7;
const ACTION_GAP: f32 = 23.5;
const BUTTON_HEIGHT: f32 = 37.5;
const BUTTON_PADDING: f32 = 12.5;
const BUTTON_RADIUS: f32 = 8.0;

fn rgb(hex: u32, alpha: f32) -> Hsla {
    let mut color = gpui::rgb(hex);
    color.a = alpha;
    color.into()
}

fn ink(color: ardia_theme::color::RgbaColor) -> Hsla {
    crate::primitives::theme_bridge::hsla(color)
}

pub fn days_left(
    deadline: Option<ardia_theme::theme_look::MigrationDeadline>,
    today: chrono::NaiveDate,
) -> u32 {
    deadline
        .and_then(|d| chrono::NaiveDate::from_ymd_opt(d.year, d.month, d.day))
        .map_or(0, |deadline| {
            u32::try_from((deadline - today).num_days().max(0)).unwrap_or(u32::MAX)
        })
}

pub fn title(banner: &MigrationBanner, days: u32) -> String {
    let text = match (&banner.title_one_day, days) {
        (Some(one), 1) => one,
        _ => &banner.title,
    };
    text.replace("{days}", &days.to_string())
}

fn unit(banner: &MigrationBanner, days: u32) -> String {
    match (days, &banner.unit, &banner.unit_one_day) {
        (1, _, Some(one)) => one.clone(),
        (1, None, None) => crate::i18n::t("Day").to_owned(),
        (_, Some(many), _) => many.clone(),
        _ => crate::i18n::t("Days").to_owned(),
    }
}

pub fn banner_rect(layout: &ChromeLayout, shown: bool) -> Option<Rect> {
    if !shown || layout.page_full_screen {
        return None;
    }
    let room = (layout.card.h - layout.toolbar).max(0.0);
    let height = MIGRATION_BANNER_HEIGHT.min(room / 2.0);
    (height > 0.0).then(|| {
        Rect::new(
            layout.card.x,
            layout.card.y + layout.card.h - height,
            layout.card.w,
            height,
        )
    })
}

pub fn migration_banner(c: &Chrome) -> Option<AnyElement> {
    let rect = c.layout.migration_banner()?;
    let banner = ardia_theme::theme_look::migration_banner()?;
    let colors = banner.colors;
    let corner = px(c.layout.frame.radius);
    let days = days_left(banner.until, chrono::Local::now().date_naive());
    let title = title(&banner, days);
    let half = |top: bool| {
        div().w_full().h(px(BADGE_HEIGHT / 2.0)).bg(ink(if top {
            colors.badge_top
        } else {
            colors.badge_bottom
        }))
    };
    let badge = div()
        .relative()
        .w(px(BADGE_WIDTH))
        .h(px(BADGE_HEIGHT))
        .rounded(px(BADGE_RADIUS))
        .overflow_hidden()
        .child(half(true))
        .child(half(false))
        .child(
            div()
                .absolute()
                .left_0()
                .w_full()
                .top(px(BADGE_HEIGHT / 2.0 - 0.25))
                .h(px(0.5))
                .bg(ink(colors.badge_seam)),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(18.75))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink(colors.text))
                .child(days.to_string()),
        );
    let counter = div()
        .flex()
        .flex_col()
        .items_center()
        .pt(px(BADGE_TOP))
        .child(badge)
        .child(
            div()
                .mt(px(UNIT_TOP))
                .text_size(px(11.0))
                .line_height(px(14.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink(colors.unit))
                .child(unit(&banner, days)),
        );
    let words = div()
        .flex_1()
        .min_w_0()
        .pt(px(TEXT_TOP))
        .flex()
        .flex_col()
        .gap(px(LINE_GAP))
        .child(
            div()
                .truncate()
                .text_size(px(14.5))
                .line_height(px(18.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(ink(colors.text))
                .child(title.clone()),
        )
        .children(banner.detail.clone().map(|detail| {
            div()
                .truncate()
                .text_size(px(11.75))
                .line_height(px(15.0))
                .font_weight(FontWeight::MEDIUM)
                .text_color(ink(colors.detail))
                .child(detail)
        }));
    let learn_more = c.active.map(|tab| {
        let host = std::sync::Arc::clone(c.host);
        let window = c.window.id.clone();
        let tab = tab.id.clone();
        div()
            .id("migration-banner-learn-more")
            .debug_selector(|| "migration-banner-learn-more".into())
            .a11y(Role::Link, "Learn more")
            .text_size(px(13.5))
            .font_weight(FontWeight::MEDIUM)
            .text_color(ink(colors.link))
            .child(crate::i18n::t("Learn more"))
            .on_click(move |_, _, _| {
                crate::pages::links::open_url(
                    &host,
                    &window,
                    &tab,
                    LEARN_MORE_URL,
                    crate::pages::links::OpenMode::Foreground,
                )
            })
    });
    let button_label = banner
        .button
        .unwrap_or_else(|| crate::i18n::t("Import").to_owned());
    let button = div()
        .id("migration-banner-move")
        .debug_selector(|| "migration-banner-move".into())
        .a11y(Role::Button, button_label.clone())
        .h(px(BUTTON_HEIGHT))
        .px(px(BUTTON_PADDING))
        .flex()
        .items_center()
        .rounded(px(BUTTON_RADIUS))
        .bg(ink(colors.button))
        .shadow(vec![gpui::BoxShadow {
            color: rgb(0x000000, 0.18),
            offset: gpui::point(px(0.0), px(0.5)),
            blur_radius: px(1.0),
            spread_radius: px(0.0),
            inset: false,
        }])
        .text_size(px(14.0))
        .font_weight(FontWeight::MEDIUM)
        .text_color(ink(colors.button_text))
        .child(button_label)
        .on_click(
            c.emit
                .click(Msg::Utility(crate::host::UtilityWindowKind::Import)),
        );
    Some(
        div()
            .id("migration-banner")
            .debug_selector(|| "migration-banner".into())
            .a11y(Role::Alert, title)
            .absolute()
            .left(px(rect.x))
            .top(px(rect.y))
            .w(px(rect.w))
            .h(px(rect.h))
            .rounded_bl(corner)
            .rounded_br(corner)
            .overflow_hidden()
            .occlude()
            .bg(ink(colors.fill))
            .flex()
            .items_start()
            .gap(px(TEXT_GAP))
            .pl(px(SIDE_INSET))
            .child(counter)
            .child(words)
            .child(
                div()
                    .h_full()
                    .pr(px(TRAILING_INSET))
                    .flex()
                    .items_center()
                    .gap(px(ACTION_GAP))
                    .children(learn_more)
                    .child(button),
            )
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .w_full()
                    .h(px(1.0))
                    .bg(rgb(0x000000, 0.12)),
            )
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn layout(page_full_screen: bool) -> ChromeLayout {
        crate::window::layout::chrome_layout(crate::window::layout::LayoutInput {
            width: 1200.0,
            height: 800.0,
            layout: ardia_state::model::EffectiveLayout::ArcSidebar,
            inset: 9.0,
            sidebar_width: 236.0,
            trailing: false,
            dock: 0.0,
            peek: 0.0,
            compact: false,
            full_screen: false,
            titled_by_desktop: false,
            page_full_screen,
            has_sidebar: true,
            field_hidden: false,
            window_radius: crate::window::layout::WINDOW_CORNER_RADIUS,
            window_edge_radius: crate::window::layout::WINDOW_CORNER_RADIUS,
        })
    }

    #[test]
    fn the_countdown_counts_whole_days_to_the_deadline_and_stops_at_zero() {
        let deadline = Some(ardia_theme::theme_look::MigrationDeadline {
            year: 2026,
            month: 12,
            day: 22,
        });
        let on = |day| chrono::NaiveDate::from_ymd_opt(2026, 12, day).expect("a date");
        assert_eq!(days_left(deadline, on(17)), 5);
        assert_eq!(days_left(deadline, on(21)), 1);
        assert_eq!(days_left(deadline, on(22)), 0);
        assert_eq!(days_left(deadline, on(30)), 0);
        assert_eq!(days_left(None, on(17)), 0);
        let banner = MigrationBanner {
            until: deadline,
            title: "{days} days left".to_owned(),
            title_one_day: Some("1 day left".to_owned()),
            detail: None,
            unit: None,
            unit_one_day: None,
            button: None,
            colors: Default::default(),
        };
        assert_eq!(title(&banner, 5), "5 days left");
        assert_eq!(title(&banner, 1), "1 day left");
        assert_eq!(title(&banner, 0), "0 days left");
        let plain = MigrationBanner {
            title_one_day: None,
            ..banner
        };
        assert_eq!(title(&plain, 1), "1 days left");
    }

    #[test]
    fn the_banner_takes_the_bottom_of_the_card_only_when_shown() {
        let laid = layout(false);
        assert_eq!(banner_rect(&laid, false), None);
        let banner = banner_rect(&laid, true).expect("a banner");
        assert_eq!(banner.x, laid.card.x);
        assert_eq!(banner.w, laid.card.w);
        assert_eq!(banner.h, MIGRATION_BANNER_HEIGHT);
        assert_eq!(banner.y + banner.h, laid.card.y + laid.card.h);
        assert_eq!(banner_rect(&layout(true), true), None);
    }
}
