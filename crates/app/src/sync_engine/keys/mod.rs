use std::path::{Path, PathBuf};
pub use sync::keys::*;

pub use crate::platform::sync_keys::*;

#[cfg(all(test, not(windows)))]
mod windows;
#[cfg(all(test, not(windows)))]
pub use windows::SealedKeyStore;

pub fn uses_keychain(data_dir: &Path, scratch: bool) -> bool {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .filter(|home| !home.is_empty())
        .map(PathBuf::from);
    let default = crate::cli::default_data_dir(home.as_deref(), &|name| std::env::var(name).ok());
    !scratch && data_dir == default
}

pub fn for_cold_start(data_dir: &Path, scratch: bool) -> Box<dyn KeyStore> {
    let keys = store_for(data_dir, scratch);
    #[cfg(test)]
    let keys = crate::race_lab::held_key::on_cold_start(data_dir, keys);
    keys
}

#[cfg(test)]
mod tests;
