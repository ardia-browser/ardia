use std::path::PathBuf;
use std::sync::{Arc, Weak};

use ardia_ui::host_data::HostTopics;
use parking_lot::Mutex;
use serde_json::Value;

use super::{ConfigTheme, ThemeName};
use crate::coordinator::AppCoordinator;

static CURRENT: Mutex<Option<Arc<ConfigTheme>>> = Mutex::new(None);

pub fn start(coordinator: &Arc<AppCoordinator>, config_dir: PathBuf) {
    let theme = wired(coordinator, config_dir);
    let old = CURRENT.lock().replace(Arc::clone(&theme));
    if let Some(old) = old {
        old.stop();
    }
    let carried = crate::counted::carried();
    let reader = Arc::downgrade(coordinator);
    let spawned = std::thread::Builder::new()
        .name("config-theme".into())
        .spawn(move || {
            let _counting = carried.enter();
            read_at_launch(&theme, &reader);
            theme.watch();
            theme.reconcile();
        });
    if let Err(error) = spawned {
        log::warn!("[config] the theme reader didn't start: {error}");
        coordinator.post(AppCoordinator::end_launch_config_read);
    }
}

pub(crate) fn read_at_launch(theme: &ConfigTheme, coordinator: &Weak<AppCoordinator>) {
    theme.reconcile();
    if let Some(c) = coordinator.upgrade() {
        c.post(AppCoordinator::end_launch_config_read);
    }
}

pub fn wired(coordinator: &Arc<AppCoordinator>, config_dir: PathBuf) -> Arc<ConfigTheme> {
    let signal: Weak<AppCoordinator> = Arc::downgrade(coordinator);
    let mut theme = ConfigTheme::new(config_dir, move || {
        if let Some(c) = signal.upgrade() {
            c.theme_stale();
            c.signal.emit(HostTopics::PLUGINS);
        }
    });
    if cfg!(target_os = "linux") && !coordinator.config.scratch {
        theme = theme.with_linux_cli(std::env::var_os("ARDIA_CONFIG_HOME").map(PathBuf::from));
    }
    let theme = Arc::new(theme);
    let plugins: Weak<AppCoordinator> = Arc::downgrade(coordinator);
    theme.on_plugins(move || plugins.upgrade().and_then(|c| c.plugins_v3()));
    let sizer: Weak<AppCoordinator> = Arc::downgrade(coordinator);
    theme.on_sidebar_width(move |width| {
        if let Some(c) = sizer.upgrade() {
            c.post(move |c| {
                let width = f64::from(width.round());
                if (c.store().snapshot().settings.sidebar_width - width).abs() >= 0.5 {
                    let _ = c.dispatch_action(ardia_state::Action::UpdateSettings {
                        patch: ardia_state::settings::SettingsPatch::new()
                            .set("sidebarWidth", width),
                        from_sync: false,
                    });
                }
            });
        }
    });
    let reader: Weak<AppCoordinator> = Arc::downgrade(coordinator);
    let last_read_settings: Mutex<Option<Option<Value>>> = Mutex::new(None);
    theme.on_settings(move |doc| {
        let Some(c) = reader.upgrade() else {
            return Vec::new();
        };
        let state = c.store().snapshot();
        let read = crate::config_settings::read(doc, &state.settings, &state.profile_order);
        let file_settings = doc.get("settings").cloned();
        let file_changed = {
            let mut last = last_read_settings.lock();
            let changed = last.as_ref() != Some(&file_settings);
            *last = Some(file_settings);
            changed
        };
        let differs = !crate::config_settings::changed(&read.values, &state.settings).is_empty();
        if differs && !file_changed {
            let values = read.values.clone();
            c.post(move |c| {
                let settings = &c.store().snapshot().settings;
                if !crate::config_settings::changed(&values, settings).is_empty() {
                    ardia_telemetry::counts::count("config_settings_kept_your_choice");
                }
            });
        }
        if file_changed {
            let values = read.values;
            if crate::plugins::defaults::sets_custom_motion(&values) {
                ardia_telemetry::counts::count(crate::plugins::defaults::CHROME_MOTION_CUSTOM);
            }
            c.post(move |c| c.apply_config_settings(&values));
        }
        read.problems
    });
    let noticer: Weak<AppCoordinator> = Arc::downgrade(coordinator);
    theme.on_folder_changed(move || {
        if let Some(c) = noticer.upgrade() {
            c.post(|c| c.check_approval_notices(false));
        }
    });
    let poster: Weak<AppCoordinator> = Arc::downgrade(coordinator);
    theme.on_problems(move |problems| {
        if let Some(c) = poster.upgrade() {
            c.post(move |_| crate::config_problems::report(problems));
        }
    });
    theme
}

pub fn plugins_changed(coordinator: &AppCoordinator) {
    let current = CURRENT.lock().clone();
    let Some(theme) = current else {
        return;
    };
    if !matches!(theme.shown_name(), Some(ThemeName::Plugin { .. }))
        && !theme.follows_plugin_default()
    {
        return;
    }
    coordinator.post(move |_| {
        if !matches!(theme.shown_name(), Some(ThemeName::Plugin { .. }))
            && !theme.plugin_default_moved()
        {
            return;
        }
        let carried = crate::counted::carried();
        let _ = std::thread::Builder::new()
            .name("config-theme".into())
            .spawn(move || {
                let _counting = carried.enter();
                theme.plugins_changed();
            });
    });
}

pub fn stop() {
    let current = CURRENT.lock().take();
    if let Some(theme) = current {
        theme.stop();
    }
}
