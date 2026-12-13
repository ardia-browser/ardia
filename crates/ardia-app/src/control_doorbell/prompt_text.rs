const CONTROLS: &[(char, char)] = &[
    ('\u{0000}', '\u{001f}'),
    ('\u{007f}', '\u{009f}'),
    ('\u{061c}', '\u{061c}'),
    ('\u{200b}', '\u{200f}'),
    ('\u{2028}', '\u{202e}'),
    ('\u{2060}', '\u{206f}'),
    ('\u{feff}', '\u{feff}'),
];

pub fn prompt_text(text: &str, limit: usize) -> String {
    let kept: Vec<char> = text
        .chars()
        .filter(|c| !CONTROLS.iter().any(|(lo, hi)| (lo..=hi).contains(&c)))
        .take(limit.saturating_add(1))
        .collect();
    if kept.len() > limit {
        let mut cut: String = kept[..limit.saturating_sub(1)].iter().collect();
        cut.push('…');
        cut
    } else {
        kept.into_iter().collect()
    }
}
