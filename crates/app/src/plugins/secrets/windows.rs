mod text;

use crate::os_secrets::sealed_folder::{CONNECTED_ACCOUNTS, SealedFolder};
use text::text_of;

pub const INDEX_UNREADABLE: &str =
    "Ardia's list of this plugin's saved secrets can't be read, so Ardia leaves it alone.";

pub fn leftover(plugin: &str, count: usize) -> String {
    let _ = plugin;
    match count {
        0 => "Its secrets may still be saved in Ardia's Secrets folder. Add the plugin again, then remove it to delete them.".to_owned(),
        1 => "1 secret is still saved in Ardia's Secrets folder. Add the plugin again, then remove it to delete the secret.".to_owned(),
        count => format!(
            "{count} secrets are still saved in Ardia's Secrets folder. Add the plugin again, then remove it to delete them."
        ),
    }
}

fn folder() -> SealedFolder {
    crate::os_secrets::real_folder(CONNECTED_ACCOUNTS)
}

pub fn get(account: &str) -> Result<Option<String>, String> {
    folder()
        .load(account)
        .and_then(|found| text_of(found.as_deref().map(Vec::as_slice)))
}

pub fn set(account: &str, value: &str) -> Result<(), String> {
    folder().save(account, value.as_bytes())
}

pub fn delete(account: &str) -> Result<(), String> {
    folder().delete(account)
}

#[cfg(test)]
mod tests {
    use super::leftover;

    #[test]
    fn what_a_removal_left_says_to_add_the_plugin_back_before_removing_it() {
        for count in [0, 1, 3] {
            let said = leftover("v3.mine", count);
            assert!(
                said.contains("Add the plugin again, then remove it"),
                "{said}"
            );
        }
    }
}
