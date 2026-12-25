use std::sync::Arc;

use ardia_shell::{HostModule, Signature};
use ardia_state::{Action, BrowserState, NewTab, TabId};
use serde_json::{Value, json};

use super::{
    PluginCtx, STOPPED, active_tab, options_arg, plugin_openable_url, text_arg, visible_tab,
};

const MAX_SEARCH_CHARS: usize = 600;

pub(super) fn register(module: HostModule, ctx: &Arc<PluginCtx>) -> HostModule {
    let split_ctx = Arc::clone(ctx);
    let search_ctx = Arc::clone(ctx);
    module
        .async_fn(
            "openInSplit",
            Signature::new()
                .param("url", "string")
                .opt_param("options", "{ beside?: string }")
                .returns("{ tabId: string; split: boolean }"),
            move |args, responder| {
                split_ctx.io(responder, move |ctx| open(ctx, &args));
            },
        )
        .sync_fn(
            "searchUrl",
            Signature::new().param("query", "string").returns("string"),
            move |args| {
                let state = search_ctx.env.state().ok_or(STOPPED)?;
                search_url(&state, &text_arg(&args, 0, "query")?).map(Value::String)
            },
        )
}

fn search_url(state: &BrowserState, query: &str) -> Result<String, String> {
    let words = query
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .collect::<Vec<_>>()
        .join(" ");
    let query: String = words.chars().take(MAX_SEARCH_CHARS).collect();
    if query.is_empty() {
        return Err("query must hold some text".into());
    }
    let url = state.default_search_engine().search_url(&query);
    plugin_openable_url(&url)?;
    Ok(url)
}

fn open(ctx: &PluginCtx, args: &[Value]) -> Result<Value, String> {
    let url = plugin_openable_url(&text_arg(args, 0, "url")?)?;
    let options = options_arg(args, 1);
    let state = ctx.env.state().ok_or(STOPPED)?;
    let beside = match options.get("beside").and_then(Value::as_str) {
        Some(raw) => visible_tab(ctx, raw)?,
        None => active_tab(&state, ctx.effective.private_windows)
            .map(|tab| TabId::new(tab.id))
            .ok_or("there's no tab to open beside")?,
    };
    let page = state
        .tab(beside.as_str())
        .ok_or_else(|| format!("there's no tab {beside}"))?;
    ctx.audit
        .record("tabs", &format!("open {url} in a split beside {beside}"));
    let tab = ctx
        .env
        .dispatch(Action::NewTab {
            window: page.window_id.clone(),
            tab: NewTab {
                url: Some(url),
                profile: Some(page.profile_id.clone()),
                container: page.container_id.clone(),
                opener: Some(beside.clone()),
                background: true,
                opens_split: true,
                ..NewTab::default()
            },
        })?
        .ok_or("the tab didn't open")?;
    let split = ctx
        .env
        .dispatch_outcome(Action::SplitLinkTab {
            tab: tab.clone(),
            page: beside,
        })
        .is_ok_and(|outcome| outcome.split.is_some());
    if !split {
        ctx.env.dispatch(Action::ActivateTab { tab: tab.clone() })?;
    }
    Ok(json!({ "tabId": tab.to_string(), "split": split }))
}

#[cfg(test)]
mod tests {
    use super::super::MAX_URL_BYTES;
    use super::*;

    #[test]
    fn a_plugin_search_uses_the_default_engine_and_never_leaves_its_query() {
        let state = BrowserState::default();
        let engine = state.default_search_engine();
        assert_eq!(
            search_url(&state, "  dissolution\n consent & more ").unwrap(),
            engine.search_url("dissolution consent & more")
        );
        assert!(search_url(&state, " \n\u{7} ").is_err());
        let long = search_url(&state, &"😀".repeat(9000)).unwrap();
        assert!(long.len() <= MAX_URL_BYTES);
        assert!(!search_url(&state, "x&q=y#z").unwrap().contains("&q=y#z"));
    }
}
