use std::borrow::Cow;
use std::collections::HashSet;
use std::ops::Range;

use usvg::roxmltree::{Document, Node, ParsingOptions};

const STYLE_ATTRIBUTES: [&str; 18] = [
    "color",
    "display",
    "fill",
    "fill-opacity",
    "fill-rule",
    "opacity",
    "stop-color",
    "stop-opacity",
    "stroke",
    "stroke-dasharray",
    "stroke-dashoffset",
    "stroke-linecap",
    "stroke-linejoin",
    "stroke-miterlimit",
    "stroke-opacity",
    "stroke-width",
    "style",
    "visibility",
];

pub(super) fn resolved(text: &str) -> Cow<'_, str> {
    if !text
        .as_bytes()
        .windows(4)
        .any(|word| word.eq_ignore_ascii_case(b"var("))
    {
        return Cow::Borrowed(text);
    }
    let options = ParsingOptions {
        allow_dtd: false,
        nodes_limit: super::favicon::MAX_SVG_NODES,
        ..ParsingOptions::default()
    };
    let Ok(document) = Document::parse_with_options(text, options) else {
        return Cow::Borrowed(text);
    };
    let declared = declared_variables(&document);
    let mut replaced = String::with_capacity(text.len());
    let mut copied = 0;
    for range in document
        .descendants()
        .flat_map(|node| styled_ranges(node, text))
    {
        if range.start < copied {
            continue;
        }
        replaced.push_str(&text[copied..range.start]);
        copied = range.end;
        let value = &text[range];
        match replace_variables(value, &declared) {
            Some(resolved) => replaced.push_str(&resolved),
            None => replaced.push_str(value),
        }
    }
    replaced.push_str(&text[copied..]);
    Cow::Owned(replaced)
}

fn styled_ranges(node: Node, text: &str) -> Vec<Range<usize>> {
    let mut ranges: Vec<_> = node
        .attributes()
        .filter(|attribute| STYLE_ATTRIBUTES.contains(&attribute.name()))
        .map(|attribute| attribute.range_value())
        .collect();
    if is_stylesheet(node) {
        ranges.extend(stylesheet_range(node, text));
    }
    ranges
}

fn is_stylesheet(node: Node) -> bool {
    node.is_element() && node.tag_name().name() == "style"
}

fn stylesheet_range(style: Node, text: &str) -> Option<Range<usize>> {
    let element = style.range();
    let attributes_end = style
        .attributes()
        .map(|attribute| attribute.range().end)
        .max()
        .unwrap_or(element.start);
    let start = attributes_end + text[attributes_end..element.end].find('>')? + 1;
    let length = text[start..element.end].rfind("</")?;
    Some(start..start + length)
}

fn is_css_name_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '-' | '_')
}

fn split_css_name(text: &str) -> (&str, &str) {
    text.split_at(
        text.find(|c: char| !is_css_name_char(c))
            .unwrap_or(text.len()),
    )
}

fn declared_variables(document: &Document) -> HashSet<String> {
    let mut declared = HashSet::new();
    for node in document.descendants() {
        if is_stylesheet(node) {
            for css in node.children().filter_map(|child| child.text()) {
                note_declarations(css, &mut declared);
            }
        }
        if let Some(css) = node.attribute("style") {
            note_declarations(css, &mut declared);
        }
    }
    declared
}

fn note_declarations(css: &str, declared: &mut HashSet<String>) {
    let css = without_comments(css);
    for declaration in css.split([';', '{', '}']) {
        if let Some((name, _)) = declaration.split_once(':')
            && name.trim().starts_with("--")
        {
            declared.insert(name.trim().to_owned());
        }
    }
}

fn without_comments(css: &str) -> String {
    let mut kept = String::with_capacity(css.len());
    let mut rest = css;
    while let Some((before, comment)) = rest.split_once("/*") {
        kept.push_str(before);
        rest = comment.split_once("*/").map_or("", |(_, after)| after);
    }
    kept.push_str(rest);
    kept
}

fn variable_fallback<'a>(arguments: &'a str, declared: &HashSet<String>) -> Option<&'a str> {
    let (name, after) = split_css_name(arguments.trim_start());
    if !name.starts_with("--") || declared.contains(name) {
        return None;
    }
    Some(after.trim_start().strip_prefix(',')?.trim_start())
}

fn replace_variables(value: &str, declared: &HashSet<String>) -> Option<String> {
    let mut replaced = String::with_capacity(value.len());
    let mut opened_by_variable = Vec::new();
    let mut rest = value;
    while let Some(at) = rest.find(['(', ')']) {
        let (before, bracket) = rest.split_at(at);
        if let Some(after) = bracket.strip_prefix(')') {
            rest = after;
            replaced.push_str(before);
            if opened_by_variable.pop() != Some(true) {
                replaced.push(')');
            }
            continue;
        }
        rest = &bracket[1..];
        let fallback = before
            .len()
            .checked_sub(3)
            .and_then(|at| before.split_at_checked(at))
            .filter(|(_, function)| function.eq_ignore_ascii_case("var"))
            .map(|(head, _)| head)
            .filter(|head| !head.ends_with(is_css_name_char))
            .zip(variable_fallback(rest, declared));
        opened_by_variable.push(fallback.is_some());
        if let Some((head, fallback)) = fallback {
            replaced.push_str(head);
            rest = fallback;
        } else {
            replaced.push_str(before);
            replaced.push('(');
        }
    }
    replaced.push_str(rest);
    (!opened_by_variable.contains(&true)).then_some(replaced)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn css_variables_without_a_usable_fallback_leave_the_svg_as_written() {
        for body in [
            "<path fill='#f00'/>",
            "<path fill='var(--a)'/>",
            "<path fill='var(--a, #f00'/><path fill='#00f)'/>",
            "<path fill='myvar(--a, #f00)'/>",
            "<path fill='var(a, #f00)'/>",
        ] {
            let svg = format!("<svg>{body}</svg>");
            assert_eq!(resolved(&svg), svg);
        }
        assert_eq!(
            resolved("<svg><path fill='var(--a, #f00)' stroke='var(--b, #0f0'/></svg>"),
            "<svg><path fill='#f00' stroke='var(--b, #0f0'/></svg>"
        );
        let broken = "<svg><path fill='var(--a, #f00)'>";
        assert_eq!(resolved(broken), broken);
    }

    #[test]
    fn only_styles_are_rewritten() {
        for body in [
            "<path class='var(--a,red)' id='var(--a,red)'/>",
            "<title>]var(--a,])></title>",
            "<!-- var(--a,red) -->",
        ] {
            let svg = format!("<svg>{body}</svg>");
            assert_eq!(resolved(&svg), svg);
        }
        assert_eq!(
            resolved("<svg><style id='>'><![CDATA[.a>b{fill:var(--a,red)}]]></style></svg>"),
            "<svg><style id='>'><![CDATA[.a>b{fill:red}]]></style></svg>"
        );
        let nested = "<svg><style>a{}<g fill='var(--a,red)'/></style><style/></svg>";
        assert_eq!(
            resolved(nested),
            "<svg><style>a{}<g fill='red'/></style><style/></svg>"
        );
    }

    #[test]
    fn a_variable_the_svg_sets_itself_keeps_its_var() {
        let filled = "<path fill='var(--a, red)'/>";
        for style in [
            "<style>:root{--a : blue}</style>",
            "<style>:root{--a/**/:blue}</style>",
            "<style>:root{--a&#58;blue}</style>",
            "<style>:root{color:red;--a:blue}</style>",
            "<g style='--a:blue'/>",
        ] {
            let svg = format!("<svg>{style}{filled}</svg>");
            assert_eq!(resolved(&svg), svg);
        }
        for unset in [
            "<style>/* --a: blue */</style>",
            "<!--a: demo-->",
            "<style>.b--a:hover{color:red}</style>",
        ] {
            assert_eq!(
                resolved(&format!("<svg>{unset}{filled}</svg>")),
                format!("<svg>{unset}<path fill='red'/></svg>")
            );
        }
    }

    #[test]
    fn deeply_nested_css_variables_resolve_without_recursing() {
        let depth = super::super::favicon::MAX_DATA_URI / 10;
        let filled = |value: &str| format!("<svg><path fill='{value}'/></svg>");
        let nested = format!("{}#f00{}", "var(--a,".repeat(depth), ")".repeat(depth));
        assert!(resolved(&filled(&nested)) == filled("#f00"));
        let unclosed = filled(&"var(--a,".repeat(depth));
        assert!(resolved(&unclosed) == unclosed);
    }
}
