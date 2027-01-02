use std::io::Read;
use std::path::Path;

use crate::fs_modes::OpenFlags;

use serde_json::Value;

use super::manifest::{MAX_MANIFEST_BYTES, ManifestV3};

pub fn permissions(path: &Path, crx: bool) -> Result<Vec<String>, String> {
    let text = if crx {
        let mut bytes = Vec::new();
        let file = std::fs::OpenOptions::new()
            .read(true)
            .open_flags(crate::fs_modes::NO_WAIT | crate::fs_modes::NO_FOLLOW)
            .open(path)
            .map_err(|error| error.to_string())?;
        let metadata = file.metadata().map_err(|error| error.to_string())?;
        if !metadata.is_file() || metadata.len() > super::staging::MAX_STAGE_BYTES {
            return Err("the extension package must be a bounded regular file".into());
        }
        file.take(super::staging::MAX_STAGE_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|error| error.to_string())?;
        if bytes.len() as u64 > super::staging::MAX_STAGE_BYTES {
            return Err("the extension package is too large".into());
        }
        super::crx::id_from_bytes(&bytes)?;
        let length = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let archive = crate::import_readers::zip::Archive::open_unambiguous(&bytes, 12 + length)?;
        let entries: Vec<_> = archive
            .entries
            .iter()
            .filter(|entry| entry.name == "manifest.json")
            .collect();
        if entries.len() != 1 || entries[0].size as u64 > MAX_MANIFEST_BYTES {
            return Err("the package needs one bounded manifest.json".into());
        }
        String::from_utf8(archive.extract(entries[0])?).map_err(|error| error.to_string())?
    } else {
        super::staging::read_plugin_file(path, "manifest.json", MAX_MANIFEST_BYTES)?
    };
    let doc: Value = serde_json::from_str(&text).map_err(|error| error.to_string())?;
    if !doc.is_object() {
        return Err("extension manifest.json must be an object".into());
    }
    let mut out = Vec::new();
    let mut collect = |value: Option<&Value>, key: &str| -> Result<(), String> {
        if let Some(value) = value {
            let values = value
                .as_array()
                .ok_or_else(|| format!("{key} must be a list"))?;
            for value in values {
                let text = value
                    .as_str()
                    .filter(|text| !text.chars().any(char::is_control))
                    .ok_or_else(|| format!("{key} must hold text without control characters"))?;
                out.push(format!("{key}: {text}"));
            }
        }
        Ok(())
    };
    for key in [
        "permissions",
        "host_permissions",
        "optional_permissions",
        "optional_host_permissions",
    ] {
        collect(doc.get(key), key)?;
    }
    if let Some(scripts) = doc.get("content_scripts") {
        for script in scripts.as_array().ok_or("content_scripts must be a list")? {
            collect(script.get("matches"), "content_scripts.matches")?;
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

pub fn load(dir: &Path, manifest: &mut ManifestV3) -> Result<(), String> {
    for extension in &mut manifest.contributions.extensions {
        let file = super::staging::plugin_file(dir, &extension.path)?;
        extension.stored_as = file.stored_as;
        extension.permissions = permissions(&file.path, extension.crx)
            .map_err(|problem| format!("{}: {problem}", extension.name))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_with_manifest(manifest: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let name = b"manifest.json";
        let mut crc = flate2::Crc::new();
        crc.update(manifest);
        let crc = crc.sum();
        out.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        out.extend_from_slice(&[0; 22]);
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(manifest);
        let directory = out.len();
        out.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        out.extend_from_slice(&[0; 12]);
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
        out.extend_from_slice(&(manifest.len() as u32).to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&[0; 12]);
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(name);
        let size = out.len() - directory;
        out.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
        out.extend_from_slice(&[0; 6]);
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&(size as u32).to_le_bytes());
        out.extend_from_slice(&(directory as u32).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    #[test]
    fn ambiguous_crx_packages_are_refused_by_permission_discovery() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("extension.crx");
        let plain = zip_with_manifest(br#"{"permissions":["storage"]}"#);
        std::fs::write(&path, super::super::crx::package(&[1u8; 16], &plain)).unwrap();
        assert_eq!(
            permissions(&path, true),
            Ok(vec!["permissions: storage".to_owned()])
        );

        let outer = zip_with_manifest(br#"{"permissions":[]}"#);
        let mut polyglot = outer.clone();
        let inner_name = b"manifest.json";
        let inner_body = br#"{"permissions":["tabs"]}"#;
        let mut crc = flate2::Crc::new();
        crc.update(inner_body);
        let local = polyglot.len();
        polyglot.extend_from_slice(&0x0403_4B50u32.to_le_bytes());
        polyglot.extend_from_slice(&[0; 22]);
        polyglot.extend_from_slice(&(inner_name.len() as u16).to_le_bytes());
        polyglot.extend_from_slice(&0u16.to_le_bytes());
        polyglot.extend_from_slice(inner_name);
        polyglot.extend_from_slice(inner_body);
        let directory = polyglot.len();
        polyglot.extend_from_slice(&0x0201_4B50u32.to_le_bytes());
        polyglot.extend_from_slice(&[0; 12]);
        polyglot.extend_from_slice(&crc.sum().to_le_bytes());
        polyglot.extend_from_slice(&(inner_body.len() as u32).to_le_bytes());
        polyglot.extend_from_slice(&(inner_body.len() as u32).to_le_bytes());
        polyglot.extend_from_slice(&(inner_name.len() as u16).to_le_bytes());
        polyglot.extend_from_slice(&[0; 12]);
        polyglot.extend_from_slice(&(local as u32).to_le_bytes());
        polyglot.extend_from_slice(inner_name);
        let size = polyglot.len() - directory;
        polyglot.extend_from_slice(&0x0605_4B50u32.to_le_bytes());
        polyglot.extend_from_slice(&[0; 6]);
        polyglot.extend_from_slice(&1u16.to_le_bytes());
        polyglot.extend_from_slice(&(size as u32).to_le_bytes());
        polyglot.extend_from_slice(&(directory as u32).to_le_bytes());
        polyglot.extend_from_slice(&1u16.to_le_bytes());
        let comment_len = u16::try_from(polyglot.len() - outer.len()).unwrap();
        polyglot[outer.len() - 2..outer.len()].copy_from_slice(&comment_len.to_le_bytes());
        std::fs::write(&path, super::super::crx::package(&[1u8; 16], &polyglot)).unwrap();
        assert_eq!(
            permissions(&path, true).err().as_deref(),
            Some("The zip file can be read in more than one way")
        );

        let mut with_locator_comment = plain;
        let comment = b"comment PK\x06\x07";
        let len_at = with_locator_comment.len() - 2;
        with_locator_comment[len_at..]
            .copy_from_slice(&u16::try_from(comment.len()).unwrap().to_le_bytes());
        with_locator_comment.extend_from_slice(comment);
        std::fs::write(
            &path,
            super::super::crx::package(&[1u8; 16], &with_locator_comment),
        )
        .unwrap();
        assert_eq!(
            permissions(&path, true),
            Ok(vec!["permissions: storage".to_owned()])
        );
    }
}
