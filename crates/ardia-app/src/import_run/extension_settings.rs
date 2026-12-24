use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;

use ardia_import_readers::extension_settings;
use ardia_sync::adapters::extensions::ExtensionSettings;
use parking_lot::Mutex;

pub struct CarriedSettings {
    sources: HashMap<String, PathBuf>,
    destination: PathBuf,
    copied: Mutex<HashMap<String, Vec<PathBuf>>>,
    failed: Mutex<Vec<String>>,
}

impl CarriedSettings {
    pub fn new(sources: HashMap<String, PathBuf>, destination: PathBuf) -> CarriedSettings {
        CarriedSettings {
            sources,
            destination,
            copied: Mutex::default(),
            failed: Mutex::default(),
        }
    }

    pub fn failed(self) -> Vec<String> {
        self.failed.into_inner()
    }
}

impl ExtensionSettings for CarriedSettings {
    fn bring(&self, id: &str, quit: &AtomicBool) {
        let Some(source) = self.sources.get(id) else {
            return;
        };
        match extension_settings::copy(source, &self.destination, id, quit) {
            Ok(folders) => {
                if !folders.is_empty() {
                    ardia_telemetry::counts::count("import_extension_settings_copied");
                }
                self.copied.lock().insert(id.to_owned(), folders);
            }
            Err(problem) => {
                log::warn!("[import] an extension's settings didn't come over: {problem}");
                ardia_telemetry::counts::count("import_extension_settings_failed");
                self.failed.lock().push(id.to_owned());
            }
        }
    }

    fn discard(&self, id: &str) {
        if let Some(folders) = self.copied.lock().remove(id) {
            extension_settings::discard(&folders);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    #[test]
    fn discarding_never_removes_settings_the_import_didnt_bring() {
        let (source, here) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let folder = format!("Local Extension Settings/{ID}");
        for root in [&source, &here] {
            std::fs::create_dir_all(root.path().join(&folder)).unwrap();
            std::fs::write(root.path().join(&folder).join("CURRENT"), "x").unwrap();
        }
        let sources = HashMap::from([(ID.to_owned(), source.path().to_owned())]);
        let settings = CarriedSettings::new(sources, here.path().to_owned());
        settings.bring(ID, &AtomicBool::new(false));
        settings.discard(ID);
        assert!(here.path().join(&folder).join("CURRENT").exists());
        assert_eq!(settings.failed(), [ID.to_owned()]);
    }
}
