use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub(crate) const GENERIC_UI_FAMILY: &str = "system-ui";

const PANGO_STYLE_WORDS: [&str; 24] = [
    "thin",
    "ultra-light",
    "extra-light",
    "light",
    "semi-light",
    "book",
    "regular",
    "normal",
    "medium",
    "semi-bold",
    "demi-bold",
    "bold",
    "ultra-bold",
    "extra-bold",
    "heavy",
    "black",
    "italic",
    "oblique",
    "condensed",
    "semi-condensed",
    "expanded",
    "small-caps",
    "ultra-heavy",
    "semibold",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum DesktopFamily {
    Gnome,
    Kde,
    Other,
}

pub(crate) fn desktop_family(current_desktop: Option<&str>) -> DesktopFamily {
    let Some(desktops) = current_desktop else {
        return DesktopFamily::Other;
    };
    let names: Vec<String> = desktops
        .split(':')
        .map(|name| name.trim().to_ascii_lowercase())
        .collect();
    let has = |wanted: &[&str]| names.iter().any(|name| wanted.contains(&name.as_str()));
    if has(&["kde", "plasma"]) {
        DesktopFamily::Kde
    } else if has(&[
        "gnome",
        "unity",
        "budgie",
        "pantheon",
        "cinnamon",
        "x-cinnamon",
        "mate",
        "cosmic",
    ]) {
        DesktopFamily::Gnome
    } else {
        DesktopFamily::Other
    }
}

pub(crate) fn pango_family(description: &str) -> Option<String> {
    let description = description.trim().trim_matches('\'').trim();
    let mut words: Vec<&str> = description
        .trim_end_matches(',')
        .split_whitespace()
        .collect();
    if words
        .last()
        .is_some_and(|last| last.trim_end_matches("px").parse::<f32>().is_ok())
    {
        words.pop();
    }
    while words.len() > 1
        && words
            .last()
            .is_some_and(|last| PANGO_STYLE_WORDS.contains(&last.to_ascii_lowercase().as_str()))
    {
        words.pop();
    }
    let family = words.join(" ").trim_end_matches(',').trim().to_owned();
    (!family.is_empty()).then_some(family)
}

pub(crate) fn kde_family(kdeglobals: &str) -> Option<String> {
    let mut in_general = false;
    for line in kdeglobals.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_general = line == "[General]";
            continue;
        }
        if !in_general {
            continue;
        }
        if let Some(value) = line.strip_prefix("font=") {
            let family = value.split(',').next().unwrap_or_default().trim();
            return (!family.is_empty()).then(|| family.to_owned());
        }
    }
    None
}

pub(crate) fn gtk_settings_family(settings_ini: &str) -> Option<String> {
    let mut in_settings = false;
    for line in settings_ini.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            in_settings = line == "[Settings]";
            continue;
        }
        if !in_settings {
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        if key.trim() == "gtk-font-name" {
            return pango_family(value.trim().trim_matches('"'));
        }
    }
    None
}

fn config_home() -> Option<PathBuf> {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| {
            std::env::var_os("HOME")
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
                .map(|home| home.join(".config"))
        })
}

fn read_small(path: &Path) -> Option<String> {
    const MAX_BYTES: u64 = 256 * 1024;
    let meta = std::fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_BYTES {
        return None;
    }
    std::fs::read_to_string(path).ok()
}

fn gsettings_font() -> Option<String> {
    let gsettings = ["/usr/bin/gsettings", "/bin/gsettings"]
        .into_iter()
        .map(Path::new)
        .find(|path| path.is_file())?;
    let output = Command::new(gsettings)
        .args(["get", "org.gnome.desktop.interface", "font-name"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|output| output.status.success())?;
    pango_family(&String::from_utf8_lossy(&output.stdout))
}

fn gtk_family(config: &Path) -> Option<String> {
    ["gtk-4.0", "gtk-3.0"]
        .into_iter()
        .filter_map(|folder| read_small(&config.join(folder).join("settings.ini")))
        .find_map(|text| gtk_settings_family(&text))
}

pub(crate) fn desktop_ui_family() -> String {
    let config = config_home();
    let desktop = desktop_family(std::env::var("XDG_CURRENT_DESKTOP").ok().as_deref());
    let found = match desktop {
        DesktopFamily::Gnome => gsettings_font(),
        DesktopFamily::Kde => config
            .as_deref()
            .and_then(|config| read_small(&config.join("kdeglobals")))
            .and_then(|text| kde_family(&text)),
        DesktopFamily::Other => None,
    }
    .or_else(|| config.as_deref().and_then(gtk_family));
    found.unwrap_or_else(|| GENERIC_UI_FAMILY.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_family_out_of_a_pango_description() {
        for (description, family) in [
            ("'Adwaita Sans 11'", "Adwaita Sans"),
            ("Cantarell 11", "Cantarell"),
            ("Ubuntu Sans Medium 11", "Ubuntu Sans"),
            ("Noto Sans, Bold Italic 10", "Noto Sans"),
            ("Inter Variable 10.5", "Inter Variable"),
            ("Fira Sans", "Fira Sans"),
            ("Black 12", "Black"),
        ] {
            assert_eq!(
                pango_family(description).as_deref(),
                Some(family),
                "{description}"
            );
        }
        assert_eq!(pango_family("''"), None);
        assert_eq!(pango_family("11"), None);
    }

    #[test]
    fn reads_the_general_font_from_kdeglobals_only() {
        let kdeglobals = "[WM]\nfont=Wrong,9\n\n[General]\nColorScheme=BreezeDark\nfont=Noto Sans,10,-1,5,50,0,0,0,0,0\nfixed=Hack,10\n";
        assert_eq!(kde_family(kdeglobals).as_deref(), Some("Noto Sans"));
        assert_eq!(kde_family("[General]\nfixed=Hack,10\n"), None);
    }

    #[test]
    fn reads_gtk_font_name_from_the_settings_group() {
        let settings = "[Settings]\ngtk-theme-name=Adwaita-dark\ngtk-font-name = \"Inter 10\"\n";
        assert_eq!(gtk_settings_family(settings).as_deref(), Some("Inter"));
        assert_eq!(
            gtk_settings_family("[Other]\ngtk-font-name=Inter 10\n"),
            None
        );
    }

    #[test]
    fn sorts_desktops_by_where_they_keep_their_font() {
        assert_eq!(desktop_family(Some("ubuntu:GNOME")), DesktopFamily::Gnome);
        assert_eq!(desktop_family(Some("KDE")), DesktopFamily::Kde);
        assert_eq!(desktop_family(Some("X-Cinnamon")), DesktopFamily::Gnome);
        assert_eq!(desktop_family(Some("Hyprland")), DesktopFamily::Other);
        assert_eq!(desktop_family(None), DesktopFamily::Other);
    }
}
