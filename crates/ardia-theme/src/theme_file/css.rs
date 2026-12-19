use super::*;

pub(crate) fn css_color(color: RgbaColor) -> String {
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let alpha = byte(color.a);
    let rgb = format!(
        "#{:02X}{:02X}{:02X}",
        byte(color.r),
        byte(color.g),
        byte(color.b)
    );
    if alpha == 255 {
        rgb
    } else {
        format!("{rgb}{alpha:02X}")
    }
}

fn css_name(role: &str) -> String {
    let mut out = String::from("--ardia-");
    for c in role.chars() {
        if c.is_ascii_uppercase() {
            out.push('-');
            out.push(c.to_ascii_lowercase());
        } else if c.is_ascii_alphanumeric() || c == '-' {
            out.push(c);
        }
    }
    out
}

pub fn css_roles(roles: &ColorRoles) -> Vec<(String, String)> {
    let mut scratch = *roles;
    let mut out: Vec<(String, String)> = Vec::new();
    for name in ROLE_NAMES {
        let value = match slot(&mut scratch, name) {
            Some(Slot::Color(color)) => css_color(*color),
            Some(Slot::Number(number, _, _)) if number.is_finite() => number.to_string(),
            _ => continue,
        };
        out.push((css_name(name), value));
    }
    out.push((css_name("background"), css_color(roles.card)));
    out.push((css_name("text"), css_color(roles.text_primary)));
    out
}

pub fn plugin_page_css(roles: &ColorRoles) -> String {
    let scheme = if roles.dark { "dark" } else { "light" };
    let fallback = |role: &str, system: &str| format!("var({}, {system})", css_name(role));
    let mut lines = vec![":root {".to_owned(), format!("  color-scheme: {scheme};")];
    lines.extend(
        css_roles(roles)
            .into_iter()
            .map(|(name, value)| format!("  {name}: {value};")),
    );
    lines.push("}".to_owned());
    lines.push("*, *::before, *::after { box-sizing: border-box; }".to_owned());
    lines.push(format!(
        "html, body {{ margin: 0; padding: 0; background: {}; color: {}; }}",
        fallback("background", "Canvas"),
        fallback("text", "CanvasText")
    ));
    lines.push(
        "body { font: 13px/1.4 -apple-system, BlinkMacSystemFont, system-ui, sans-serif; -webkit-font-smoothing: antialiased; }"
            .to_owned(),
    );
    lines.push(format!(
        "a {{ color: {}; }}",
        fallback("accent", "LinkText")
    ));
    lines.push(format!(
        "::selection {{ background: {}; }}",
        fallback("selection", "Highlight")
    ));
    lines.push(String::new());
    lines.join("\n")
}
