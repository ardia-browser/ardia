use super::*;

pub(super) fn option_rows(view: &SettingsWindowView, name: &str) -> Vec<AnyElement> {
    let Some(disclosure) = view
        .host
        .access_disclosures()
        .into_iter()
        .find(|disclosure| disclosure.id == name)
    else {
        return Vec::new();
    };
    let p = view.look.p;
    disclosure
        .options
        .iter()
        .map(|switch| {
            let emit = view.emit.clone();
            let plugin = disclosure.id.clone();
            let option = switch.id.clone();
            let selector = format!("plugin-option:{plugin}:{option}");
            let mut option_row = row(selector.clone(), &p).title(switch.title.clone());
            if !switch.description.is_empty() {
                option_row = option_row.description(switch.description.clone());
            }
            let toggle = format!("toggle:{selector}");
            tagged(
                selector,
                option_row.child(tagged(
                    toggle.clone(),
                    Toggle::new(SharedString::from(toggle), switch.on, &p)
                        .native(true)
                        .label(format!("{} for {}", switch.title, disclosure.title))
                        .on_toggle(move |on, window, cx| {
                            let change = crate::plugins::disclosure::OptionChange {
                                plugin: plugin.clone(),
                                option: option.clone(),
                                on,
                            };
                            let command = format!(
                                "option:{}",
                                crate::plugins::disclosure::option_command(&change)
                            );
                            emit.send(cmd(command), window, cx)
                        }),
                )),
            )
        })
        .collect()
}

pub(super) fn plugin_toggle(view: &SettingsWindowView, detail: &PluginDetail) -> AnyElement {
    let emit = view.emit.clone();
    let name = detail.name.clone();
    let reviewed = detail.access_hash.clone();
    let selector = format!("toggle:plugin:{name}");
    div()
        .debug_selector(move || selector)
        .child(
            Toggle::new(
                SharedString::from(format!("toggle:plugin:{name}")),
                detail.enabled,
                &view.look.p,
            )
            .label(if detail.title.is_empty() {
                detail.name.clone()
            } else {
                detail.title.clone()
            })
            .disabled(!detail.loads && !detail.enabled)
            .asks_first(!detail.enabled)
            .on_toggle(move |on, window, cx| {
                let command = if on {
                    format!("on:{reviewed}:{name}")
                } else {
                    format!("off:{name}")
                };
                emit.send(cmd(command), window, cx)
            }),
        )
        .into_any_element()
}

pub(super) fn plugin_row(view: &SettingsWindowView, name: &str) -> AnyElement {
    let p = view.look.p;
    let detail = view
        .host
        .plugin_detail(name)
        .unwrap_or_else(|| PluginDetail {
            name: name.to_owned(),
            title: name.to_owned(),
            ..PluginDetail::default()
        });
    let title = match &detail.version {
        Some(version) if detail.loads => format!("{} {version}", detail.title),
        _ => detail.title.clone(),
    };
    let emit = view.emit.clone();
    let open = name.to_owned();
    tagged(
        format!("plugin:{name}"),
        row(format!("plugin:{name}"), &p)
            .title(title)
            .description(plugin_row_line(&detail))
            .icon(
                div()
                    .size(px(PLUGIN_ICON_BOX))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(symbol_icon(
                        detail
                            .icon
                            .clone()
                            .unwrap_or_else(|| "puzzlepiece".to_owned()),
                        Icon::Puzzle,
                        PLUGIN_ICON,
                        p.icon,
                    )),
            )
            .on_click(move |_, window, cx| emit.send(cmd(format!("open:{open}")), window, cx))
            .child(plugin_toggle(view, &detail)),
    )
}
