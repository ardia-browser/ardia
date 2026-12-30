use super::*;
use adapters::profile_config::{PREFIX, SCOPE, apply_legacy_links, legacy_groups, owner_of};
use state::{
    Action,
    settings::SettingsPatch,
    sync_engine::{
        IndexMap,
        scope::{SyncFile, Transport, parse_sync_file},
    },
};
use std::collections::BTreeSet;

#[derive(Default)]
pub(crate) enum LegacyLinks {
    #[default]
    Unchanged,
    Publish(IndexMap<String, String>),
    Adopt(Value),
}

const MODE: &str = "spaces-mode";
const SEEN: &str = "spacesMode";

pub(super) fn seen_revision(doc: &SyncDoc) -> u64 {
    doc.extra
        .get(SEEN)
        .and_then(|v| v["revision"].as_u64())
        .unwrap_or_default()
}

fn incomplete() -> TransportError {
    TransportError::Failed("Sync paused. Ardia couldn’t verify the Spaces conversion. Check that all devices are up to date and the folder has finished syncing.".into())
}

pub(super) fn scope(revision: u64, name: &str) -> String {
    if revision % 2 == 1 {
        format!("spaces-{revision}:{name}")
    } else {
        name.into()
    }
}

impl SyncFolder {
    fn complete_files(&self, name: &str) -> Result<Vec<(String, String)>, TransportError> {
        let listing = self.read(name, &[])?;
        if !listing.pending.is_empty()
            || !listing.damaged.is_empty()
            || listing.files.len() != listing.present.len()
        {
            return Err(incomplete());
        }
        Ok(listing.files)
    }

    fn spaces_mode(&self) -> Result<(u64, Value), TransportError> {
        let mut latest = (0, Value::Null);
        for (_, data) in self.complete_files(MODE)? {
            let row: Value = serde_json::from_str(&data).map_err(|_| incomplete())?;
            let revision = row["revision"]
                .as_u64()
                .filter(|n| *n > 0)
                .ok_or_else(incomplete)?;
            if row["version"] != 1
                || row["enabled"] != (revision % 2 == 1)
                || row["complete"] != true
                || !(row["retained"].is_null() || row["retained"].is_object())
            {
                return Err(incomplete());
            }
            if revision > latest.0 {
                latest = (revision, row["retained"].clone());
            }
        }
        Ok(latest)
    }

    fn publish_mode(&self, revision: u64, retained: &Value) -> Result<(), TransportError> {
        let row = serde_json::json!({
            "version": 1, "revision": revision, "enabled": revision % 2 == 1,
            "complete": true, "retained": retained
        });
        self.write(MODE, &row.to_string()).map(|_| ())
    }

    fn restore_data(&self, from: &str, to: &str) -> Result<(), TransportError> {
        use state::sync_engine::{Op, flush, pull};
        let device = uuid::Uuid::new_v4().simple().to_string();
        let mut clock = Clock::new(&device, None);
        let read = |name: &str, clock: &mut Clock| {
            let mut data = ScopeState::default();
            pull(
                &mut data,
                self,
                name,
                clock,
                now_ms(),
                &ScopeOptions::default(),
            )?;
            if data.pending > 0 || !data.damaged.is_empty() {
                return Err(incomplete());
            }
            Ok(data)
        };
        let source = read(from, &mut clock)?;
        let mut dest = read(to, &mut clock)?;
        let prefixes = [
            adapters::BOOKMARK,
            adapters::HISTORY,
            adapters::passwords::PASSWORD,
            adapters::extensions::EXTENSION,
        ];
        for prefix in prefixes {
            let mut values = source.visible(prefix);
            for (key, value) in dest.visible(prefix) {
                if values.get(&key) == Some(&value) {
                    values.shift_remove(&key);
                } else {
                    values.entry(key).or_insert(Value::Null);
                }
            }
            dest.outbox.extend(values.into_iter().map(|(k, v)| Op {
                k,
                v,
                h: clock.tick(),
            }));
        }
        if !dest.outbox.is_empty() {
            flush(
                &mut dest,
                self,
                to,
                &device,
                &now_ms,
                &mut ScopeOptions::default(),
            )?;
            let saved = read(to, &mut clock)?;
            if prefixes
                .iter()
                .any(|prefix| saved.visible(prefix) != source.visible(prefix))
            {
                return Err(incomplete());
            }
        }
        Ok(())
    }

    fn restore_profiles(
        &self,
        remote: u64,
        groups: IndexMap<String, String>,
        retained: &mut Value,
    ) -> Result<IndexMap<String, String>, TransportError> {
        let mut representatives = std::collections::HashMap::new();
        let mut targets = IndexMap::new();
        for (id, owner) in &groups {
            let rep = if groups.get(owner) == Some(owner) {
                owner
            } else {
                *representatives.entry(owner).or_insert(id)
            };
            if id == rep && state::profile_circles::independent_id(owner) {
                retained[owner] = Value::String(rep.clone());
            }
            if id == rep && owner != rep {
                self.restore_data(&scope(remote, &profile_scope(owner)), &profile_scope(rep))?;
            }
            targets.insert(id.clone(), rep.clone());
        }
        Ok(targets)
    }

    fn convert_scopes(&self, revision: u64, scopes: &Scopes) -> Result<(), TransportError> {
        let mut remaining = BTreeSet::from([APP_SCOPE.to_owned()]);
        remaining.extend(scopes.keys().filter(|s| s.starts_with("p:dp-")).cloned());
        if let Some(config) = scopes.get(SCOPE) {
            for (_, row) in config.records_with(PREFIX) {
                if let Some(owner) = owner_of(&row.v)
                    && state::profile_circles::independent_id(owner)
                {
                    remaining.insert(profile_scope(owner));
                }
            }
        }
        while let Some(name) = remaining.pop_first() {
            let from = scope(revision - 1, &name);
            let to = scope(revision, &name);
            let files = self.complete_files(&from)?;
            let present: std::collections::HashMap<_, _> =
                self.complete_files(&to)?.into_iter().collect();
            for (id, payload) in files {
                if name == APP_SCOPE {
                    let mut add = |key: &str| {
                        if let Some(sid) = key.strip_prefix(adapters::PROFILE) {
                            remaining.insert(profile_scope(sid));
                        }
                    };
                    match parse_sync_file(&payload).ok_or_else(incomplete)? {
                        SyncFile::Log(log) => log.ops.iter().for_each(|op| add(&op.k)),
                        SyncFile::Snapshot(snapshot) => {
                            snapshot.records.keys().for_each(|key| add(key))
                        }
                    }
                }
                if let Some(existing) = present.get(&id) {
                    if existing != &payload {
                        return Err(incomplete());
                    }
                    continue;
                }
                let dest = to.clone();
                self.unless_quitting(move |v| v.write_record(&dest, &payload, &id))
                    .ok_or(TransportError::Cancelled)??;
            }
        }
        Ok(())
    }
}

impl SyncEngine {
    pub(super) fn cycle_spaces(
        &self,
        inner: &mut Inner,
        vault: &SyncFolder,
        device: &str,
        retiring: bool,
        force_passwords: bool,
    ) -> Result<u64, TransportError> {
        let (seen, last_choice, rebuilding) = {
            let doc = inner.doc.lock();
            (
                seen_revision(&doc),
                doc.extra
                    .get(SEEN)
                    .and_then(|v| v["choice"].as_u64())
                    .unwrap_or_default(),
                reseeding(&doc),
            )
        };
        let (mut remote, mut retained) = vault.spaces_mode()?;
        if remote == 0 && rebuilding && seen > 0 {
            vault.publish_mode(seen, &retained)?;
            remote = seen;
        }
        if remote < seen
            || (remote > seen && vault.complete_files(&scope(remote, APP_SCOPE))?.is_empty())
        {
            return Err(incomplete());
        }
        let state = self.host.state();
        let enabled = state.settings.spaces_enabled;
        let choice = state.settings_meta.choice_revision("spacesEnabled");
        let mut links = LegacyLinks::Unchanged;
        let mut target = vault.clone();
        target.revision = remote;
        if remote > seen || (seen > 0 && choice <= last_choice) {
            if enabled != (remote % 2 == 1) {
                self.host
                    .dispatch_started_by_sync(Action::UpdateSettings {
                        patch: SettingsPatch::new().set("spacesEnabled", !enabled),
                        from_sync: true,
                    })
                    .map_err(|_| incomplete())?;
                if self.host.state().settings.spaces_enabled == enabled {
                    return Err(incomplete());
                }
            }
        } else if !retiring && enabled != (remote % 2 == 1) {
            let groups = if enabled {
                None
            } else {
                if self.sync_one(inner, SCOPE, &target, device, &mut [], None)? > 0 {
                    return Err(incomplete());
                }
                Some(
                    legacy_groups(&inner.scopes[SCOPE], &inner.doc.lock(), &state)
                        .ok_or_else(incomplete)?,
                )
            };
            target.revision = remote.checked_add(1).ok_or_else(incomplete)?;
            vault.convert_scopes(target.revision, &inner.scopes)?;
            retained = Value::Null;
            if let Some(groups) = groups {
                retained = serde_json::json!({});
                let targets = vault.restore_profiles(remote, groups, &mut retained)?;
                let doc = inner.doc.lock().clone();
                let pairs = targets
                    .iter()
                    .map(|(id, owner)| (id.as_str(), owner.as_str()));
                if !apply_legacy_links(&self.host, &doc, pairs, &retained, || self.host.quitting())
                {
                    return Err(incomplete());
                }
                links = LegacyLinks::Publish(targets);
            }
        }
        let revision = target.revision;
        if revision != seen && revision % 2 == 1 {
            inner.scopes.shift_remove(SCOPE);
        }
        let adopting = remote > seen && remote % 2 == 0;
        if adopting {
            if let Some(app) = inner.scopes.get_mut(APP_SCOPE) {
                let doc = inner.doc.lock();
                app.unapplied.extend(
                    doc.profiles
                        .values()
                        .filter(|link| adapters::profile_config::active(link))
                        .map(|link| format!("{}{}", adapters::SHARE, link.sync_id)),
                );
            }
            links = LegacyLinks::Adopt(retained.take());
        }
        let pending =
            self.cycle_scopes_of(inner, &target, device, retiring, force_passwords, links)?;
        if adopting
            && inner.scopes[APP_SCOPE]
                .unapplied
                .iter()
                .any(|key| key.starts_with(adapters::SHARE))
        {
            return Err(incomplete());
        }
        if revision > remote {
            if pending > 0
                || vault.spaces_mode()?.0 != remote
                || self.host.state().settings.spaces_enabled != enabled
            {
                return Err(incomplete());
            }
            vault.publish_mode(revision, &retained)?;
        }
        if revision != seen && revision.is_multiple_of(2) {
            inner.scopes.shift_remove(SCOPE);
        }
        if revision != seen || (revision > 0 && choice != last_choice) {
            let mark = serde_json::json!({"revision":revision,"choice":choice});
            inner.doc.lock().extra.insert(SEEN.into(), mark);
            inner
                .writer
                .commit(&inner.doc, &mut inner.scopes, Live::None, Step::default())
                .map_err(|e| TransportError::Failed(e.to_string()))?;
        }
        Ok(pending)
    }
}

#[test]
fn copying_a_legacy_login_twice_preserves_one_record() {
    let (folder, client) = (tests::tmp(), tests::mac("conversion"));
    let path = client.turn_on_dir(folder.path());
    let vault = client.engine.vault(&path).unwrap();
    let name = profile_scope("dp-aaaaaaaaaaaaaaaaaaaaaaaaaa");
    let mut scopes = Scopes::default();
    scopes.insert(name.clone(), ScopeState::default());
    let login = r#"{"k":"pw:example","v":{"o":"https://example.org","u":"test","p":"sample"}}"#;
    let id = vault.write(&name, login).unwrap();
    vault.convert_scopes(1, &scopes).unwrap();
    vault.convert_scopes(2, &scopes).unwrap();
    let records = vault.complete_files(&name).unwrap();
    assert_eq!(records.len(), 1);
    assert_eq!(records[0].0, id);
}
