use gpui::{AnyElement, App, Context, IntoElement, ParentElement, Styled, Window, div};
use state::boosts::{Boost, BoostPatch, EVERY_SITE, boost_domain};

use crate::boosts::describe::site_line;
use crate::boosts::editor::BoostEditorView;
use crate::look::Palette;
use crate::primitives::controls::Toggle;
use crate::primitives::tokens::{line_height, space, type_size};
use crate::scale::px;

fn toggle_row(
    id: &'static str,
    label: &'static str,
    on: bool,
    enabled: bool,
    run: impl Fn(bool, &mut Window, &mut App) + 'static,
    p: &Palette,
) -> impl IntoElement {
    div()
        .flex()
        .flex_row()
        .items_center()
        .gap(px(space::M))
        .child(div().flex_1().text_size(px(type_size::body())).child(label))
        .child(
            Toggle::new(id, on, p)
                .panel()
                .disabled(!enabled)
                .on_toggle(run),
        )
}

impl BoostEditorView {
    fn set_domain(&mut self, domain: String) {
        self.dispatch(BoostPatch {
            domain: Some(domain),
            ..BoostPatch::default()
        });
    }

    pub(super) fn site_section(
        &self,
        stored: &Boost,
        p: &Palette,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let every = stored.domain == EVERY_SITE;
        let host = self
            .tab
            .as_ref()
            .and_then(|tab| {
                self.host
                    .store()
                    .snapshot()
                    .tab(tab.as_str())
                    .map(|tab| tab.url.clone())
            })
            .and_then(|url| {
                let host = state::omnibox::url::host_of(&url).to_ascii_lowercase();
                (!host.is_empty()).then(|| boost_domain(&host))
            });
        let can_leave_every = !every || host.is_some();
        let on_every = crate::boosts::bind(cx, move |this: &mut Self, on: bool, _, cx| {
            let domain = if on {
                EVERY_SITE.to_owned()
            } else {
                host.clone().unwrap_or_else(|| EVERY_SITE.to_owned())
            };
            this.set_domain(domain);
            cx.notify();
        });
        let on_subdomains = crate::boosts::bind(cx, |this: &mut Self, on: bool, _, cx| {
            this.dispatch(BoostPatch {
                subdomains: Some(on),
                ..BoostPatch::default()
            });
            cx.notify();
        });
        div()
            .flex()
            .flex_col()
            .gap(px(space::M))
            .child(
                div()
                    .text_size(px(type_size::caption()))
                    .line_height(px(line_height::caption()))
                    .text_color(p.text_secondary)
                    .child(format!(
                        "Applies to {}",
                        site_line(&stored.domain, stored.subdomains)
                    )),
            )
            .child(toggle_row(
                "boost-every-site",
                "Apply to Every Site",
                every,
                can_leave_every,
                on_every,
                p,
            ))
            .child(toggle_row(
                "boost-subdomains",
                "Include Subdomains",
                stored.subdomains && !every,
                !every,
                on_subdomains,
                p,
            ))
            .into_any_element()
    }
}
