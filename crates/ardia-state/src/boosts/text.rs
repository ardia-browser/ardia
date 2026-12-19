use std::cmp::Ordering;

pub fn is_js_space(c: char) -> bool {
    matches!(
        c,
        '\t' | '\n' | '\u{0b}' | '\u{0c}' | '\r' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202f}'
                | '\u{205f}'
                | '\u{3000}'
                | '\u{feff}'
    )
}

pub fn js_trim(text: &str) -> &str {
    text.trim_matches(is_js_space)
}

pub fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

pub fn has_control(text: &str) -> bool {
    text.chars().any(|c| c <= '\u{1f}' || c == '\u{7f}')
}

pub fn cmp_utf16(a: &str, b: &str) -> Ordering {
    a.encode_utf16().cmp(b.encode_utf16())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trimming_follows_the_page_script_whitespace_set() {
        assert_eq!(js_trim("\u{feff} a b \u{a0}\n"), "a b");
        assert_eq!(js_trim("\u{85}x"), "\u{85}x");
    }

    #[test]
    fn lengths_count_utf16_units_and_order_by_them() {
        assert_eq!(utf16_len("a\u{1f600}"), 3);
        assert_eq!(cmp_utf16("\u{1f600}", "\u{ffff}"), Ordering::Less);
        assert!(has_control("a\u{7f}"));
        assert!(!has_control("a b"));
    }
}
