use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use crate::ast_guard::{self, Change, FileShape};

pub(crate) fn identity_mismatch(
    indexed: Option<&str>,
    running: Option<&str>,
    binary: &Path,
) -> Option<String> {
    let indexed = indexed?;
    (running != Some(indexed)).then(|| {
        format!(
            "the connected Ardia (build {}) isn't {} (build {indexed}), so patches built against it could corrupt the app",
            running.unwrap_or("unknown"),
            binary.display()
        )
    })
}

pub(crate) fn newer_than(roots: &[PathBuf], binary: &Path) -> Option<PathBuf> {
    let built = fs::metadata(binary).and_then(|meta| meta.modified()).ok()?;
    let mut files = Vec::new();
    for root in roots {
        ast_guard::rust_files(root, &mut files);
    }
    files.into_iter().find(|file| {
        fs::metadata(file)
            .and_then(|meta| meta.modified())
            .is_ok_and(|modified| modified > built)
    })
}

pub(crate) fn landed_since(
    source: &Path,
    shapes: &HashMap<PathBuf, FileShape>,
    since: SystemTime,
) -> Option<(PathBuf, String)> {
    let mut files = Vec::new();
    ast_guard::rust_files(source, &mut files);
    files.into_iter().find_map(|path| {
        let modified = fs::metadata(&path).and_then(|meta| meta.modified()).ok()?;
        if modified < since {
            return None;
        }
        let baseline = shapes.get(&path).cloned().unwrap_or_default();
        let reason = match fs::read_to_string(&path)
            .map_err(|error| error.to_string())
            .and_then(|text| FileShape::parse(&text))
        {
            Ok(shape) => match baseline.diff(&shape) {
                Change::BodyOnly => return None,
                Change::Structural(reason) => reason,
            },
            Err(error) => format!("it no longer parses: {error}"),
        };
        Some((path, reason))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_indexed_build_may_take_patches() {
        let binary = Path::new("/t/Ardia.app/Contents/MacOS/ardia");
        assert_eq!(identity_mismatch(Some("aa"), Some("aa"), binary), None);
        assert_eq!(identity_mismatch(None, Some("bb"), binary), None);
        let other = identity_mismatch(Some("aa"), Some("bb"), binary).expect("refused");
        assert!(
            other.contains("build bb") && other.contains("build aa"),
            "{other}"
        );
        assert!(
            identity_mismatch(Some("aa"), None, binary)
                .expect("refused")
                .contains("build unknown")
        );
    }

    #[test]
    fn sources_edited_after_the_build_are_found() {
        let dir = std::env::temp_dir().join(format!("hr-wave5-stale-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(dir.join("src")).expect("made");
        let binary = dir.join("ardia");
        let source = dir.join("src/row.rs");
        fs::write(&source, "fn a() {}").expect("written");
        fs::write(&binary, "binary").expect("written");
        let stamp = |path: &Path, seconds: u64| {
            let at = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
            fs::File::options()
                .write(true)
                .open(path)
                .and_then(|file| file.set_modified(at))
                .expect("stamped");
        };
        stamp(&source, 1_000);
        stamp(&binary, 2_000);
        assert_eq!(newer_than(&[dir.join("src")], &binary), None);
        stamp(&source, 3_000);
        assert_eq!(newer_than(&[dir.join("src")], &binary), Some(source));
        fs::remove_dir_all(&dir).expect("cleaned");
    }

    #[test]
    fn a_structural_save_during_the_build_is_caught_and_a_body_edit_is_not() {
        let dir = std::env::temp_dir().join(format!("hr-wave5-landed-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("made");
        let file = dir.join("row.rs");
        fs::write(&file, "pub struct Row { a: u8 }\nfn f() { 1; }").expect("written");
        let shapes = HashMap::from([(
            file.clone(),
            FileShape::parse("pub struct Row { a: u8 }\nfn f() { 1; }").expect("parses"),
        )]);
        let since = SystemTime::UNIX_EPOCH;
        assert_eq!(landed_since(&dir, &shapes, since), None);
        fs::write(&file, "pub struct Row { a: u8 }\nfn f() { 2; }").expect("written");
        assert_eq!(landed_since(&dir, &shapes, since), None);
        fs::write(&file, "pub struct Row { a: u8, b: u8 }\nfn f() { 2; }").expect("written");
        let (path, reason) = landed_since(&dir, &shapes, since).expect("caught");
        assert_eq!(path, file);
        assert!(reason.contains("`b`"), "{reason}");
        assert_eq!(
            landed_since(
                &dir,
                &shapes,
                SystemTime::now() + std::time::Duration::from_secs(60)
            ),
            None
        );
        fs::remove_dir_all(&dir).expect("cleaned");
    }
}
