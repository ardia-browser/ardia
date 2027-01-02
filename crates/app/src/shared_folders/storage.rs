use super::*;

fn identity_value(identity: &Identity) -> Value {
    json!({"device": identity.device, "inode": identity.inode})
}

fn base_value(base: &[BaseEntry]) -> Value {
    serde_json::to_value(base).unwrap_or(Value::Array(Vec::new()))
}

type Folders = HashMap<(String, String), Folder>;

fn from_a_newer_version(doc: &Value) -> bool {
    doc.get("version")
        .and_then(Value::as_u64)
        .is_some_and(|v| v > DOC_VERSION)
}

fn folder_in(saved: &Value) -> Option<Folder> {
    let path = saved.get("path")?.as_str().filter(|p| !p.is_empty())?;
    let base = saved.get("base")?.as_array()?;
    let identity = saved.get("identity").and_then(|i| {
        Some(Identity {
            device: i.get("device")?.as_i64()?,
            inode: i.get("inode")?.as_i64()?,
        })
    });
    Some(Folder {
        path: path.to_owned(),
        base: sf::clean_base(base),
        added_at: saved.get("addedAt").and_then(Value::as_i64).unwrap_or(0),
        identity,
    })
}

fn folders_in(doc: &Value) -> Option<Folders> {
    let mut out = HashMap::new();
    for (profile, by_key) in doc.get("folders")?.as_object()? {
        for (key, saved) in by_key.as_object()? {
            out.insert((profile.clone(), key.clone()), folder_in(saved)?);
        }
    }
    Some(out)
}

fn valid_doc(bytes: &[u8]) -> bool {
    serde_json::from_slice::<Value>(bytes)
        .is_ok_and(|doc| from_a_newer_version(&doc) || folders_in(&doc).is_some())
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unusable {
    kind: std::io::ErrorKind,
    why: String,
}

impl Unusable {
    pub(super) fn new(problem: &std::io::Error) -> Self {
        Self {
            kind: problem.kind(),
            why: problem.to_string(),
        }
    }

    pub(super) fn explain(&self, data_dir: &Path) -> String {
        let fix = match self.kind {
            std::io::ErrorKind::Unsupported => "Update Ardia to use it.",
            std::io::ErrorKind::PermissionDenied => {
                "Let Ardia read and write it, and Ardia loads it within a minute."
            }
            _ => {
                "Put a good copy there and Ardia loads it within a minute, or restart Ardia without the file to stop syncing shared folders."
            }
        };
        format!(
            "Ardia can't use its list of shared folders, {} ({}), so any pinned folder could be one. {fix}",
            data_dir.join(DOC).display(),
            self.why
        )
    }
}

pub fn load_folders(data_dir: &Path) -> std::io::Result<Folders> {
    Ok(read_folders(data_dir)?.unwrap_or_default())
}

pub(super) fn read_folders(data_dir: &Path) -> std::io::Result<Option<Folders>> {
    use std::io::{Error, ErrorKind};
    let path = data_dir.join(DOC);
    match std::fs::File::open(&path) {
        Ok(file) => {
            if file.metadata()?.len() > MAX_DOC_BYTES {
                return Err(Error::new(
                    ErrorKind::InvalidData,
                    "it is over the size limit",
                ));
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    }
    let recovered = crate::state_files::read_recovering(
        &path,
        MAX_DOC_BYTES,
        valid_doc,
        crate::state_files::Restore::NowUnderCallersLock,
    )?;
    let damaged = || Error::new(ErrorKind::InvalidData, "it is damaged");
    let doc: Value = match recovered.bytes {
        Some(bytes) => serde_json::from_slice(&bytes)?,
        None if recovered.primary_broken => return Err(damaged()),
        None => return Ok(None),
    };
    if from_a_newer_version(&doc) {
        return Err(Error::new(
            ErrorKind::Unsupported,
            "a newer version of Ardia wrote it",
        ));
    }
    folders_in(&doc).map(Some).ok_or_else(damaged)
}

pub fn save_folders(
    data_dir: &Path,
    folders: &HashMap<(String, String), Folder>,
    store: Option<&BrowserStore>,
) -> std::io::Result<()> {
    let mut by_profile: std::collections::BTreeMap<String, Map<String, Value>> =
        std::collections::BTreeMap::new();
    for ((profile, key), f) in folders {
        let mut entry = Map::new();
        entry.insert("path".into(), f.path.clone().into());
        entry.insert("base".into(), base_value(&f.base));
        entry.insert("addedAt".into(), f.added_at.into());
        if let Some(identity) = &f.identity {
            entry.insert("identity".into(), identity_value(identity));
        }
        by_profile
            .entry(profile.clone())
            .or_default()
            .insert(key.clone(), Value::Object(entry));
    }
    let folders: Map<String, Value> = by_profile
        .into_iter()
        .map(|(k, v)| (k, Value::Object(v)))
        .collect();
    let text = json!({"folders": folders, "version": DOC_VERSION}).to_string();
    if text.len() as u64 > MAX_DOC_BYTES {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "shared folders list exceeds size limit",
        ));
    }
    let target = data_dir.join(DOC);
    let replace = || {
        ::fs::durable::replace(
            &target,
            text.as_bytes(),
            ::fs::durable::Options::keeping_backup(valid_doc),
        )
    };
    match store {
        Some(store) => store.write_fenced(replace),
        None => replace(),
    }
}

pub(super) fn icloud_drive() -> PathBuf {
    crate::sync_engine::vault::icloud_drive(
        &std::env::var_os("HOME")
            .map(PathBuf::from)
            .unwrap_or_default(),
    )
}

pub fn folder_label(path: &str) -> String {
    let drive = icloud_drive().to_string_lossy().into_owned();
    match path.strip_prefix(&format!("{drive}/")) {
        Some(rest) => std::iter::once("iCloud Drive")
            .chain(rest.split('/'))
            .collect::<Vec<_>>()
            .join(" › "),
        None => path.to_owned(),
    }
}

pub fn status_text(state: &SharedFolderState, path: &str) -> String {
    match state {
        SharedFolderState::Syncing => "Syncing…".to_owned(),
        SharedFolderState::Waiting(1) => "Waiting for 1 link to download".to_owned(),
        SharedFolderState::Waiting(n) => format!("Waiting for {n} links to download"),
        SharedFolderState::Missing => format!(
            "Can’t find the folder in {}",
            folder_label(
                &Path::new(path)
                    .parent()
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default()
            )
        ),
        SharedFolderState::Error(e) => format!("Can’t sync: {e}"),
        SharedFolderState::Paused => "Syncs when this profile is open".to_owned(),
        SharedFolderState::Synced => format!("Synced with {}", folder_label(path)),
    }
}
