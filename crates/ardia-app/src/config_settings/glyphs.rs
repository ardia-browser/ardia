fn modifier_glyph(word: &str) -> Option<&'static str> {
    Some(match word {
        "cmd" | "command" => "⌘",
        "opt" | "option" | "alt" => "⌥",
        "ctrl" | "control" => "⌃",
        "shift" => "⇧",
        "fn" => "🌐",
        _ => return None,
    })
}

pub(super) fn key_glyph(word: &str) -> Option<String> {
    let lower = word.to_lowercase();
    let named = match lower.as_str() {
        "space" => "Space",
        "tab" => "⇥",
        "return" => "↩",
        "escape" => "⎋",
        "delete" => "⌫",
        "up" => "↑",
        "down" => "↓",
        "left" => "←",
        "right" => "→",
        "home" => "↖",
        "end" => "↘",
        "pageup" => "⇞",
        "pagedown" => "⇟",
        _ => {
            let digits = lower.strip_prefix('f')?;
            let function = !digits.is_empty()
                && digits.len() <= 2
                && digits.chars().all(|c| c.is_ascii_digit());
            return function.then(|| lower.to_uppercase());
        }
    };
    Some(named.to_owned())
}

pub(super) fn word_glyphs(text: &str) -> Option<String> {
    let (words, key) = text.rsplit_once('+')?;
    if key.is_empty() {
        return None;
    }
    let mut glyphs = String::new();
    for word in words.split('+') {
        glyphs.push_str(modifier_glyph(&word.to_lowercase())?);
    }
    glyphs.push_str(&key_glyph(key).unwrap_or_else(|| key.to_owned()));
    Some(glyphs)
}
