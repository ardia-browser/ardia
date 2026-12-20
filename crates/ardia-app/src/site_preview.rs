use std::sync::Arc;
use std::time::{Duration, Instant};

use ardia_state::tabs::Tab;
use ardia_state::{BrowserState, ContainerId, ProfileId, TabId};
use ardia_ui::live::preview::{Preview, Provider, Request, Site};
use futures::FutureExt;
use serde_json::json;
use url::Url;

use crate::coordinator::AppCoordinator;

fn reader(url: &Url) -> Option<Site> {
    if url.scheme() != "https"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    match url.host_str()? {
        "github.com" => Some(Site::Github),
        "mail.google.com" if url.path().starts_with("/mail/") => Some(Site::Gmail),
        "calendar.google.com" if url.path().starts_with("/calendar/") => Some(Site::Calendar),
        "www.notion.so" | "notion.so" | "app.notion.com" => Some(Site::Notion),
        "www.figma.com" => Some(Site::Figma),
        "news.ycombinator.com" => Some(Site::HackerNews),
        _ => None,
    }
}

fn page_script(page: &Url, script: &str) -> String {
    let href = json!(page.as_str());
    format!(
        "(async () => {{
            if (location.href !== {href} || document.readyState === 'loading') return false;
            const data = await {script}();
            return location.href === {href} ? data : null;
        }})().then(data => post('result', JSON.stringify(data)), () => post('result', 'null'))"
    )
}

fn google_base(page: &Url) -> Option<String> {
    let mut path = page.path_segments()?;
    let app = path.next()?;
    let origin = page.origin().ascii_serialization();
    Some(if path.next() == Some("u") {
        let account = path.next()?.parse::<u32>().ok()?;
        format!("{origin}/{app}/u/{account}")
    } else {
        format!("{origin}/{app}")
    })
}

fn create_url(site: Site, page: &Url) -> Option<String> {
    match site {
        Site::Calendar => Some(format!("{}/r/eventedit", google_base(page)?)),
        Site::Gmail => Some(format!("{}/#inbox?compose=new", google_base(page)?)),
        Site::Figma | Site::Notion => Some(page.join("/new").ok()?.into()),
        _ => None,
    }
}

fn github_detail(path: &str) -> bool {
    let mut parts = path.trim_start_matches('/').split('/');
    matches!(parts.nth(2), Some("pull" | "issues"))
        && parts
            .next()
            .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

fn clean(value: &str, limit: usize) -> String {
    value
        .chars()
        .filter(|c| {
            !c.is_control() && !matches!(c, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
        .take(limit)
        .collect()
}

fn destination(page: &Url, target: &Url) -> bool {
    if target.origin() != page.origin()
        || !target.username().is_empty()
        || target.password().is_some()
        || target.as_str().len() >= 4096
    {
        return false;
    }
    let path = target.path();
    match reader(page) {
        Some(Site::Github) => github_detail(path) && target.query().is_none(),
        Some(Site::HackerNews) => {
            path == "/item"
                && target.query().is_some_and(|query| {
                    query
                        .strip_prefix("id=")
                        .is_some_and(|id| id.parse::<u64>().is_ok())
                })
        }
        Some(Site::Gmail) => google_base(page)
            .is_some_and(|base| target.as_str().starts_with(&format!("{base}/#inbox"))),
        Some(Site::Calendar) => google_base(page)
            .is_some_and(|base| target.as_str().starts_with(&format!("{base}/r/eventedit/"))),
        Some(Site::Figma) => matches!(
            path.split('/').nth(1),
            Some("file" | "design" | "board" | "slides")
        ),
        Some(Site::Notion) => path
            .as_bytes()
            .last_chunk::<32>()
            .is_some_and(|id| id.iter().all(u8::is_ascii_hexdigit)),
        None => false,
    }
}

fn validated(mut preview: Preview, page: &Url) -> Preview {
    preview.label = clean(&preview.label, 64).into();
    preview.empty = clean(&preview.empty, 140).into();
    preview.rows.truncate(5);
    for row in &mut preview.rows {
        row.title = clean(&row.title, 180).into();
        row.detail = clean(&row.detail, 140).into();
        row.badge = clean(&row.badge, 16).into();
        row.mark = clean(&row.mark, 12).into();
        row.url = Url::parse(&row.url)
            .ok()
            .filter(|target| destination(page, target))
            .map(String::from)
            .unwrap_or_default();
    }
    preview
}

#[derive(PartialEq, Eq)]
struct Document {
    tab: TabId,
    profile: ProfileId,
    container: Option<ContainerId>,
    address: String,
    navigation: u64,
    commit: u64,
}

impl Document {
    fn new(app: &AppCoordinator, tab: &Tab) -> Self {
        Self {
            tab: tab.id.clone(),
            profile: tab.profile_id.clone(),
            container: tab.container_id.clone(),
            address: tab.url.clone(),
            navigation: tab.page.nav_seq,
            commit: app.document_of(&tab.id),
        }
    }
}

#[derive(Default)]
pub(crate) struct Cache(std::collections::VecDeque<(Document, Instant, Preview)>);

impl Cache {
    fn get(&mut self, key: &Document, now: Instant) -> Option<Preview> {
        self.0.retain(|(_, until, _)| now < *until);
        self.0
            .iter()
            .find(|(doc, _, _)| doc == key)
            .map(|(_, _, data)| data.clone())
    }

    fn invalidate(&mut self, tab: &TabId) {
        self.0.retain(|(doc, _, _)| &doc.tab != tab);
    }

    fn put(&mut self, key: Document, now: Instant, data: &Preview) {
        self.invalidate(&key.tab);
        if !data.rows.is_empty() || data.cache_empty {
            self.0.truncate(7);
            self.0
                .push_front((key, now + Duration::from_secs(10), data.clone()));
        }
    }
}

fn same_address(address: &str, page: &Url) -> bool {
    address == page.as_str() || Url::parse(address).ok().as_ref() == Some(page)
}

fn matches_source(tab: &Tab, source: &Tab, page: &Url) -> bool {
    source.profile_id == tab.profile_id
        && source.container_id == tab.container_id
        && same_address(&source.url, page)
}

fn awaiting_page(data: &serde_json::Value, loading: bool, wake: Option<u64>, commit: u64) -> bool {
    data == false || (data.is_null() && (loading || wake == Some(commit)))
}

impl AppCoordinator {
    fn preview_tab(&self, id: &TabId, page: &Url, site: Site) -> Option<Arc<Tab>> {
        let state = self.store().snapshot();
        let tab = state.tab(id.as_str())?;
        if !state.settings.show_site_previews
            || !state.settings.show_tab_hover_menu
            || tab.is_incognito()
            || !same_address(&tab.url, page)
            || reader(page) != Some(site)
        {
            return None;
        }
        let source = ardia_state::pin_share::holder_of(&state, id).unwrap_or(tab);
        matches_source(tab, source, page).then(|| source.clone())
    }

    fn preview_source(&self, id: &TabId, page: &Url, site: Site) -> Option<(TabId, Option<u64>)> {
        let source = self.preview_tab(id, page, site)?;
        let wake = (!source.page.has_page() || source.live.discarded)
            .then(|| self.document_of(&source.id));
        if wake.is_some() {
            self.mark_page_awake(&source);
            if let Some(tab) = self.engine_tab(&source.id)
                && let Some(engine) = self.engine()
            {
                let _ = engine.tab_command(tab, ardia_engine::TabCommand::LoadIfNeeded);
            }
        }
        Some((source.id.clone(), wake))
    }

    async fn preview_data(
        &self,
        id: &TabId,
        page: &Url,
        site: Site,
        script: &str,
    ) -> Option<Preview> {
        let clock = self.clock();
        let (source, wake) = self.preview_source(id, page, site)?;
        let deadline = clock.now() + Duration::from_secs(12);
        let script = page_script(page, script);
        while clock.now() < deadline {
            let tab = self.preview_tab(id, page, site)?;
            if tab.id != source {
                return None;
            }
            let loading = tab.live.loading;
            let ready = tab.page.has_page()
                && !tab.live.discarded
                && (!loading
                    || matches!(site, Site::Github | Site::HackerNews) && tab.live.progress > 0.2)
                && (self.engine_tab(&source).is_some() || crate::webkit::page::has(&source));
            if ready {
                let document = Document::new(self, &tab);
                let remaining = deadline.saturating_duration_since(clock.now());
                let data = self
                    .evaluate_page_within(&source, &script, remaining.min(Duration::from_secs(6)))
                    .await;
                let current = self.preview_tab(id, page, site)?;
                if !current.live.discarded
                    && current.page.has_page()
                    && Document::new(self, &current) == document
                    && let Some(data) = data
                    && !awaiting_page(
                        &data,
                        loading || current.live.loading,
                        wake,
                        document.commit,
                    )
                {
                    let mut preview = validated(serde_json::from_value(data).ok()?, page);
                    preview.document = (document.navigation, document.commit);
                    if !loading && !current.live.loading {
                        self.site_previews
                            .lock()
                            .put(document, clock.now(), &preview);
                    }
                    return Some(preview);
                }
            }
            clock
                .sleep("site-preview-load", Duration::from_millis(80))
                .await
                .ok()?;
        }
        None
    }
}

impl Provider for AppCoordinator {
    fn site(&self, state: &BrowserState, tab: &Tab) -> Option<Site> {
        let page = Url::parse(&tab.url).ok()?;
        let site = reader(&page)?;
        if let Some(holder) = ardia_state::pin_share::holder_of(state, &tab.id)
            && !matches_source(tab, holder, &page)
        {
            return None;
        }
        Some(site)
    }

    fn document(&self, tab: &Tab) -> u64 {
        self.document_of(&tab.id)
    }

    fn read_preview(&self, tab: &Tab, force: bool) -> Option<Request> {
        let page = Url::parse(&tab.url).ok()?;
        let site = reader(&page)?;
        let source = self.preview_tab(&tab.id, &page, site)?;
        let cached = if force {
            self.site_previews.lock().invalidate(&source.id);
            None
        } else if !source.page.has_page() || source.live.discarded || source.live.loading {
            None
        } else {
            let document = Document::new(self, &source);
            self.site_previews.lock().get(&document, self.clock().now())
        };
        let script = match site {
            Site::Github => include_str!("github_preview.js"),
            Site::Calendar | Site::Gmail => include_str!("google_preview.js"),
            Site::Figma | Site::Notion | Site::HackerNews => include_str!("library_preview.js"),
        };
        let coordinator = self.weak();
        let id = tab.id.clone();
        let create = create_url(site, &page);
        let read = async move {
            coordinator
                .upgrade()?
                .preview_data(&id, &page, site, script)
                .await
        }
        .boxed_local();
        Some(Request {
            cached,
            create,
            read,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supported_sites_work_in_regular_tabs() {
        for (address, expected) in [
            ("https://github.com/a/b/pull/12/files", Some(Site::Github)),
            ("https://github.com/a/b/issues/92", Some(Site::Github)),
            ("https://github.com/a/b", Some(Site::Github)),
            (
                "https://calendar.google.com/calendar/u/1/r",
                Some(Site::Calendar),
            ),
            ("https://mail.google.com/mail/u/0/", Some(Site::Gmail)),
            ("https://www.notion.so/", Some(Site::Notion)),
            ("https://www.figma.com/design/abc", Some(Site::Figma)),
            ("https://news.ycombinator.com/", Some(Site::HackerNews)),
            ("https://mail.google.com/", None),
            ("https://www.youtube.com/watch?v=abc", None),
            ("https://mail.google.com.example.org/", None),
            ("https://github.com:8888/", None),
            ("http://github.com/", None),
        ] {
            assert_eq!(reader(&Url::parse(address).unwrap()), expected, "{address}");
        }
    }

    #[test]
    fn compose_stays_in_the_current_google_account() {
        let page = Url::parse("https://mail.google.com/mail/u/2/#inbox").unwrap();
        assert_eq!(
            create_url(Site::Gmail, &page).unwrap(),
            "https://mail.google.com/mail/u/2/#inbox?compose=new"
        );
        let page = Url::parse("https://calendar.google.com/calendar/u/1/r").unwrap();
        assert_eq!(
            create_url(Site::Calendar, &page).unwrap(),
            "https://calendar.google.com/calendar/u/1/r/eventedit"
        );
        let page = Url::parse("https://calendar.google.com/calendar/u/unknown/r").unwrap();
        assert_eq!(create_url(Site::Calendar, &page), None);
    }

    #[test]
    fn row_links_stay_on_the_preview_origin() {
        let page = Url::parse("https://github.com/").unwrap();
        let data = json!({"label":"test", "empty":"", "rows": [
            {"title":"one", "detail":"", "url":"javascript:alert(1)"},
            {"title":"two", "detail":"", "url":"https://github.com@bad.example/"},
            {"title":"three", "detail":"", "url":"https://github.com/a/b/pull/7"},
        ]});
        let result = validated(serde_json::from_value(data).unwrap(), &page);
        assert!(result.rows[0].url.is_empty());
        assert!(result.rows[1].url.is_empty());
        assert_eq!(result.rows[2].url, "https://github.com/a/b/pull/7");
    }

    #[test]
    fn links_cannot_switch_accounts_or_open_unrelated_pages() {
        let inbox = Url::parse("https://mail.google.com/mail/u/1/#inbox").unwrap();
        let other = inbox.join("/mail/u/2/#inbox/thread").unwrap();
        assert!(!destination(&inbox, &other));
        assert!(destination(&inbox, &inbox.join("#inbox/thread").unwrap()));
        let github = Url::parse("https://github.com/").unwrap();
        assert!(!destination(&github, &github.join("logout").unwrap()));
        assert!(destination(
            &github,
            &github.join("a/b/pull/1/checks").unwrap()
        ));
    }

    #[test]
    fn untrusted_rows_are_bounded_and_plain_text() {
        let page = Url::parse("https://github.com/").unwrap();
        let row = json!({"title": "a\n\u{202e}b", "detail":"x".repeat(200), "url":""});
        let data = json!({"label":"test", "empty":"", "rows": vec![row; 8]});
        let result = validated(serde_json::from_value(data).unwrap(), &page);
        assert_eq!(result.rows.len(), 5);
        assert_eq!(result.rows[0].title, "ab");
        assert_eq!(result.rows[0].detail.len(), 140);
    }

    #[test]
    fn cached_rows_require_the_same_tab_and_document_and_expire() {
        let world = crate::tab_lifecycle::tests::World::new(1);
        let state = world.app.store().snapshot();
        let tab = state.tabs[&world.front].as_ref();
        let now = world.app.clock().now();
        let mut cache = Cache::default();
        let mut data: Preview = serde_json::from_value(json!({
            "label":"Inbox", "rows":[{"title":"Subject", "detail":"", "url":""}], "empty":""
        }))
        .unwrap();
        let key = Document::new(&world.app, tab);
        cache.put(Document::new(&world.app, tab), now, &data);
        assert!(cache.get(&key, now).is_some());
        let mut changed = Document::new(&world.app, tab);
        changed.navigation += 1;
        assert!(cache.get(&changed, now).is_none());
        let mut other = Document::new(&world.app, tab);
        other.tab = world.hidden[0].clone();
        assert!(cache.get(&other, now).is_none());
        let mut other = Document::new(&world.app, tab);
        other.profile = ProfileId::new("other");
        assert!(cache.get(&other, now).is_none());
        let mut other = Document::new(&world.app, tab);
        other.container = Some(ContainerId::new("other"));
        assert!(cache.get(&other, now).is_none());
        let mut other = Document::new(&world.app, tab);
        other.address.push_str("#different");
        assert!(cache.get(&other, now).is_none());
        world
            .app
            .note_document(&tab.id, ardia_state::model::PageEngine::Chromium);
        assert!(cache.get(&Document::new(&world.app, tab), now).is_none());
        assert!(cache.get(&key, now + Duration::from_secs(10)).is_none());
        let key = Document::new(&world.app, tab);
        cache.put(Document::new(&world.app, tab), now, &data);
        data.rows.clear();
        data.cache_empty = true;
        cache.put(Document::new(&world.app, tab), now, &data);
        assert!(cache.get(&key, now).unwrap().rows.is_empty());
        data.cache_empty = false;
        cache.put(Document::new(&world.app, tab), now, &data);
        assert!(cache.get(&key, now).is_none());
    }

    #[test]
    fn a_preview_wakes_only_its_own_tab_without_selecting_it() {
        use ardia_state::Action;
        use ardia_state::actions::PageUpdate;
        use ardia_state::settings::SettingsPatch;
        let world = crate::tab_lifecycle::tests::World::new(2);
        let app = &world.app;
        let id = &world.hidden[0];
        let page = Url::parse("https://github.com/a/b").unwrap();
        app.dispatch_quietly(Action::UpdatePage {
            tab: id.clone(),
            update: PageUpdate {
                url: Some(page.to_string()),
                ..PageUpdate::default()
            },
        });
        app.dispatch_quietly(Action::ForgetPages {
            tabs: world.hidden.clone(),
        });
        let show = || {
            app.preview_source(id, &page, Site::Github)
                .map(|(id, _)| id)
        };
        assert!(app.store().snapshot().tabs[id].pin.is_none());
        assert!(show().is_none());
        assert!(!app.store().snapshot().tabs[id].page.has_page());
        app.dispatch_quietly(Action::UpdateSettings {
            patch: SettingsPatch::new().set("showSitePreviews", true),
            from_sync: false,
        });
        let stale = page.join("../2").unwrap();
        assert!(app.preview_source(id, &stale, Site::Github).is_none());
        assert!(!app.store().snapshot().tabs[id].page.has_page());
        assert_eq!(show().as_ref(), Some(id));
        let state = app.store().snapshot();
        assert!(state.tabs[id].page.has_page());
        let seq = state.tabs[id].page.nav_seq;
        assert_eq!(show().as_ref(), Some(id));
        assert_eq!(app.store().snapshot().tabs[id].page.nav_seq, seq);
        assert!(!state.tabs[&world.hidden[1]].page.has_page());
        assert_eq!(
            state.windows[&state.tabs[id].window_id].active_tab(),
            Some(&world.front)
        );
    }

    fn github_world() -> (crate::tab_lifecycle::tests::World, TabId, Url) {
        use ardia_state::Action;
        use ardia_state::actions::NewTab;
        use ardia_state::settings::SettingsPatch;
        let world = crate::tab_lifecycle::tests::World::new(0);
        let app = &world.app;
        let page = Url::parse("https://github.com/a/b").unwrap();
        let window = app.store().snapshot().tabs[&world.front].window_id.clone();
        app.dispatch_quietly(Action::UpdateSettings {
            patch: SettingsPatch::new().set("showSitePreviews", true),
            from_sync: false,
        });
        app.dispatch_quietly(Action::NewTab {
            window,
            tab: NewTab {
                url: Some(page.to_string()),
                background: true,
                ..NewTab::default()
            },
        });
        world.pump();
        let state = app.store().snapshot();
        let tab = state
            .tabs
            .values()
            .find(|t| t.url == page.as_str())
            .unwrap();
        (world, tab.id.clone(), page)
    }

    #[test]
    fn repeat_hovers_have_rows_before_the_first_frame_and_refresh_bypasses_them() {
        let (world, id, _) = github_world();
        let app = &world.app;
        let state = app.store().snapshot();
        let tab = &state.tabs[&id];
        let data = serde_json::from_value(json!({
            "label":"Repo", "rows":[{"title":"Build", "detail":"", "url":""}], "empty":""
        }))
        .unwrap();
        let key = Document::new(app, tab);
        app.site_previews.lock().put(key, app.clock().now(), &data);
        assert!(app.read_preview(tab, false).unwrap().cached.is_some());
        assert!(app.read_preview(tab, true).unwrap().cached.is_none());
        assert!(app.read_preview(tab, false).unwrap().cached.is_none());
        let key = Document::new(app, tab);
        app.site_previews.lock().put(key, app.clock().now(), &data);
        app.note_document(&id, ardia_state::model::PageEngine::Chromium);
        assert!(app.read_preview(tab, false).unwrap().cached.is_none());
    }

    #[test]
    fn a_bare_origin_matches_its_canonical_page_but_not_another_profile() {
        let (world, id, _) = github_world();
        let app = &world.app;
        app.dispatch_quietly(ardia_state::Action::UpdatePage {
            tab: id.clone(),
            update: ardia_state::actions::PageUpdate {
                url: Some("https://github.com".into()),
                ..Default::default()
            },
        });
        let state = app.store().snapshot();
        let tab = &state.tabs[&id];
        let page = Url::parse("https://github.com/").unwrap();
        assert_eq!(app.site(&state, tab), Some(Site::Github));
        assert!(app.preview_tab(&id, &page, Site::Github).is_some());
        let mut holder = tab.as_ref().clone();
        holder.profile_id = ProfileId::new("other");
        assert!(!matches_source(tab, &holder, &page));
    }

    #[test]
    fn a_null_result_before_the_wake_commit_is_transient() {
        let null = serde_json::Value::Null;
        assert!(awaiting_page(&null, false, Some(2), 2));
        assert!(awaiting_page(&null, true, Some(2), 3));
        assert!(!awaiting_page(&null, false, Some(2), 3));
        assert!(!awaiting_page(&null, false, None, 2));
        assert!(!awaiting_page(&json!({"rows":[]}), false, Some(2), 2));
    }

    #[test]
    fn a_discarded_preview_reloads_the_existing_engine_tab_in_the_background() {
        use ardia_engine::BrowserEngine;
        let (world, id, page) = github_world();
        let engine = world.engine_tab(&id);
        assert!(world.engine.discard(engine).unwrap());
        world.pump();
        let app = &world.app;
        assert!(app.store().snapshot().tabs[&id].live.discarded);
        assert_eq!(
            app.preview_source(&id, &page, Site::Github)
                .map(|(id, _)| id),
            Some(id.clone())
        );
        world.pump();
        let state = app.store().snapshot();
        assert_eq!(world.engine_tab(&id), engine);
        assert!(!world.engine.tab_info(engine).unwrap().discarded);
        assert!(!state.tabs[&id].live.discarded);
        assert_eq!(
            state.windows[&state.tabs[&id].window_id].active_tab(),
            Some(&world.front)
        );
    }

    #[test]
    fn a_manually_slept_pin_wakes_without_selecting_it() {
        use ardia_engine::BrowserEngine;
        use ardia_state::Action;
        use ardia_state::model::TabPin;
        let (world, id, page) = github_world();
        let app = &world.app;
        app.dispatch_quietly(Action::SetPin {
            tab: id.clone(),
            pin: Some(TabPin::TILE),
        });
        world.pump();
        let engine = world.engine_tab(&id);
        app.dispatch_quietly(Action::SleepTabs {
            tabs: vec![id.clone()],
        });
        world.pump();
        assert!(world.engine.discard(engine).unwrap());
        let before = app.store().snapshot();
        assert!(!before.tabs[&id].page.has_page());
        assert!(!before.tabs[&id].live.discarded);
        assert!(world.engine.tab_info(engine).unwrap().discarded);
        assert_eq!(
            app.preview_source(&id, &page, Site::Github)
                .map(|(id, _)| id),
            Some(id.clone())
        );
        world.pump();
        let state = app.store().snapshot();
        assert_eq!(world.engine_tab(&id), engine);
        assert!(!world.engine.tab_info(engine).unwrap().discarded);
        assert!(state.tabs[&id].page.has_page());
        assert!(!state.tabs[&id].live.discarded);
        assert_eq!(
            state.windows[&state.tabs[&id].window_id].active_tab(),
            Some(&world.front)
        );
    }

    #[test]
    fn hovering_a_shared_pin_uses_the_existing_page_in_its_original_window() {
        use ardia_state::Action;
        use ardia_state::model::TabPin;
        use ardia_state::windows::WindowKind;
        let (world, id, page) = github_world();
        let app = &world.app;
        app.dispatch_quietly(Action::SetPin {
            tab: id.clone(),
            pin: Some(TabPin::TILE),
        });
        app.dispatch_quietly(Action::OpenWindow {
            kind: WindowKind::Main,
            profile: None,
            url: None,
            frame: None,
        });
        let state = app.store().snapshot();
        let copy = state
            .tabs
            .values()
            .find(|t| t.id != id && t.url == page.as_str())
            .expect("mirrored pin");
        assert_eq!(
            app.preview_source(&copy.id, &page, Site::Github)
                .map(|(id, _)| id),
            Some(id)
        );
        assert!(!app.store().snapshot().tabs[&copy.id].page.has_page());
    }
}
