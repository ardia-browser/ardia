use crate::page::Line;
use reader_core::{Rect, TextChar, TextPage};

const MOST_ROWS: usize = 2000;
const FUNCTIONS: [&str; 33] = [
    "exp", "sin", "cos", "tan", "sec", "csc", "cot", "sinh", "cosh", "tanh", "arcsin", "arccos", "arctan", "atan", "ln", "log", "lg", "max", "min", "sup", "inf", "arg", "lim", "det", "var", "cov", "mod", "gcd", "diag", "sgn",
    "erf", "tr", "rank",
];
const PROSE: [&str; 20] = ["the", "of", "and", "is", "are", "where", "for", "we", "to", "in", "that", "with", "by", "as", "this", "which", "on", "from", "it", "be"];

pub(crate) struct Row {
    pub bbox: Rect,
    pub top: f32,
    pub bottom: f32,
    pub size: f32,
    pub words: usize,
    pub math: usize,
    pub ink: usize,
    pub text: String,
    pub tail: Option<(String, f32)>,
    pub plain: bool,
}

pub(crate) struct Formula {
    pub bbox: Rect,
    pub number: Option<String>,
    pub rows: Vec<usize>,
    pub labels: Vec<usize>,
}

struct Column {
    x0: f32,
    x1: f32,
    n: usize,
}

struct Group {
    y0: f32,
    y1: f32,
    rows: Vec<usize>,
}

fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

pub(crate) fn variation(c: char) -> bool {
    matches!(c as u32, 0xFE00..=0xFE0F)
}

fn math(c: char) -> bool {
    matches!(c as u32, 0x1D400..=0x1D7FF | 0x2190..=0x21FF | 0x2200..=0x22FF | 0x27C0..=0x27FF | 0x2980..=0x2AFF | 0x0391..=0x03F5 | 0xFE00..=0xFE0F) || "=+<>±×÷·|′".contains(c)
}

fn relation(text: &str) -> bool {
    text.chars().any(|c| "=<>≤≥≈≃∼≡∝→≪≫≠∈".contains(c))
}

pub(crate) fn equation_number(text: &str) -> bool {
    let Some(inner) = text.strip_prefix('(').and_then(|t| t.strip_suffix(')')) else { return false };
    let inner = match inner.strip_prefix(|c: char| c.is_ascii_uppercase()) {
        Some(rest) => rest.strip_prefix('.').unwrap_or(rest),
        None => inner,
    };
    let inner = inner.strip_suffix(|c: char| c.is_ascii_lowercase()).unwrap_or(inner);
    let digits = |s: &str| (1..=3).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit());
    match inner.split_once('.') {
        Some((a, b)) => digits(a) && digits(b),
        None => digits(inner),
    }
}

fn trailing_number(text: &str) -> Option<&str> {
    let text = text.trim_end();
    let at = text.rfind('(')?;
    let before = text[..at].chars().next_back()?;
    ((before.is_whitespace() || ",.;".contains(before)) && equation_number(&text[at..])).then_some(&text[at..])
}

fn height(c: &TextChar) -> f32 {
    c.quad.bbox().height()
}

fn radical(l: &Line) -> bool {
    let mut shown = l.text.chars().filter(|c| !variation(*c) && !c.is_whitespace());
    shown.next() == Some('√') && shown.next().is_none()
}

impl Row {
    pub fn of(tp: &TextPage, line: &Line) -> Row {
        let all: Vec<&TextChar> = line.chars.iter().flat_map(|r| tp.chars[r.clone()].iter()).collect();
        let real: Vec<&TextChar> = all.iter().copied().filter(|c| !c.synthetic && !c.c.is_whitespace()).collect();
        let size = median(real.iter().map(|c| height(c)).collect());
        let main: Vec<Rect> = real.iter().filter(|c| (0.85 * size..1.3 * size).contains(&height(c))).map(|c| c.quad.bbox()).collect();
        let mut words = 0;
        let mut word = String::new();
        for c in all.iter().map(|c| (!c.synthetic && c.c.is_ascii_alphabetic() && height(c) >= 0.85 * size).then_some(c.c)).chain([None]) {
            match c {
                Some(c) => word.push(c.to_ascii_lowercase()),
                None => {
                    words += usize::from(word.len() >= 2 && !FUNCTIONS.contains(&word.as_str()));
                    word.clear();
                }
            }
        }
        let tail = trailing_number(&line.text).and_then(|n| {
            let first = real.len().checked_sub(n.chars().filter(|c| !c.is_whitespace()).count())?;
            Some((n.to_string(), real.get(first)?.quad.bbox().x0))
        });
        Row {
            bbox: line.bbox,
            top: main.iter().map(|r| r.y0).fold(line.bbox.y1, f32::min),
            bottom: main.iter().map(|r| r.y1).fold(line.bbox.y0, f32::max),
            size,
            words,
            math: real.iter().filter(|c| math(c.c)).count(),
            ink: real.len(),
            text: line.text.trim().to_string(),
            tail,
            plain: line.mono || line.invisible,
        }
    }
}

fn columns(rows: &[Row]) -> Vec<Column> {
    let wide: Vec<Rect> = rows.iter().filter(|r| r.words >= 5).map(|r| r.bbox).collect();
    let usual = median(wide.iter().map(|r| r.width()).collect());
    let mut out: Vec<Column> = Vec::new();
    for r in wide.iter().filter(|r| r.width() >= 0.7 * usual && r.width() <= 1.2 * usual) {
        match out.iter_mut().find(|c| ((c.x0 + c.x1) / 2.0 - r.center().x).abs() < 0.25 * usual) {
            Some(c) => *c = Column { x0: c.x0.min(r.x0), x1: c.x1.max(r.x1), n: c.n + 1 },
            None => out.push(Column { x0: r.x0, x1: r.x1, n: 1 }),
        }
    }
    out.retain(|c| c.n >= 3);
    out
}

pub(crate) fn find(rows: &[Row]) -> Vec<Formula> {
    if rows.len() > MOST_ROWS {
        return Vec::new();
    }
    let mut taken = vec![false; rows.len()];
    let mut out = Vec::new();
    for column in columns(rows) {
        for formula in in_column(rows, &column, &taken) {
            for &i in formula.rows.iter().chain(&formula.labels) {
                taken[i] = true;
            }
            out.push(formula);
        }
    }
    out
}

fn in_column(rows: &[Row], column: &Column, taken: &[bool]) -> Vec<Formula> {
    let here: Vec<usize> = (0..rows.len())
        .filter(|&i| {
            let b = rows[i].bbox;
            !taken[i] && b.x1.min(column.x1 + 3.0) - b.x0.max(column.x0 - 3.0) >= 0.9 * b.width()
        })
        .collect();
    let at_edge = |i: usize| (rows[i].bbox.x1 - column.x1).abs() <= 4.0;
    let is_number = |i: usize| at_edge(i) && equation_number(&rows[i].text);
    let numbers: Vec<usize> = here.iter().copied().filter(|&i| is_number(i)).collect();
    let numbered_beside = |r: &Row| {
        relation(&r.text)
            && !r.text.split(|c: char| !c.is_ascii_alphabetic()).any(|w| PROSE.contains(&w.to_ascii_lowercase().as_str()))
            && numbers.iter().any(|&k| (r.bbox.y0..r.bbox.y1).contains(&rows[k].bbox.center().y))
    };
    let prose = |i: usize| {
        let r = &rows[i];
        r.plain || !is_number(i) && !numbered_beside(r) && (r.words >= 3 || r.words >= 1 && r.math == 0 && r.bbox.x0 <= column.x0 + 1.5 * r.size || r.words >= 2 && r.math * 3 < r.ink)
    };
    let text: Vec<&Row> = here.iter().filter(|&&i| prose(i)).map(|&i| &rows[i]).collect();
    let size = match median(text.iter().map(|r| r.size).collect()) {
        s if s > 0.0 => s,
        _ => 10.0,
    };
    let mut cells: Vec<usize> = here
        .iter()
        .copied()
        .filter(|&i| {
            let b = rows[i].bbox;
            !prose(i) && !text.iter().any(|p| p.bottom.min(b.y1) - p.top.max(b.y0) > 0.5 * b.height().min(p.bottom - p.top))
        })
        .collect();
    cells.sort_by(|&a, &b| rows[a].bbox.y0.total_cmp(&rows[b].bbox.y0));
    let mut groups: Vec<Group> = Vec::new();
    for i in cells {
        let b = rows[i].bbox;
        match groups.last_mut() {
            Some(g) if b.y0 - g.y1 <= 0.35 * size => {
                g.rows.push(i);
                g.y1 = g.y1.max(b.y1);
            }
            _ => groups.push(Group { y0: b.y0, y1: b.y1, rows: vec![i] }),
        }
    }
    let mut k = 1;
    while k < groups.len() {
        let (up, g) = (&groups[k - 1], &groups[k]);
        let lone = g.rows.iter().all(|&i| is_number(i))
            && g.y0 - up.y1 <= 2.0 * size
            && !up.rows.iter().any(|&i| is_number(i) || rows[i].tail.is_some())
            && !text.iter().any(|p| p.top >= up.y1 - 1.0 && p.bottom <= g.y0 + 1.0);
        if lone {
            let g = groups.remove(k);
            groups[k - 1].y1 = g.y1;
            groups[k - 1].rows.extend(g.rows);
        } else {
            k += 1;
        }
    }
    let mut out = Vec::new();
    for (k, g) in groups.iter().enumerate() {
        let (labels, body): (Vec<usize>, Vec<usize>) = g.rows.iter().copied().partition(|&i| is_number(i));
        if body.is_empty() {
            continue;
        }
        let above = text.iter().filter(|p| p.bottom <= g.y0 + 0.5 * size).map(|p| p.bottom).chain(k.checked_sub(1).map(|j| groups[j].y1)).fold(f32::MIN, f32::max);
        let below = text.iter().filter(|p| p.top >= g.y1 - 0.5 * size).map(|p| p.top).chain(groups.get(k + 1).map(|n| n.y0)).fold(f32::MAX, f32::min);
        let tail = body.iter().copied().find(|&i| at_edge(i) && rows[i].tail.is_some());
        let sum = |f: fn(&Row) -> usize| body.iter().map(|&i| f(&rows[i])).sum::<usize>();
        let stands_alone = body.iter().any(|&i| relation(&rows[i].text))
            && sum(|r| r.math) * 10 >= sum(|r| r.ink) * 3
            && sum(|r| r.ink) >= 4
            && sum(|r| r.words) <= 2
            && g.y0 - above >= 0.2 * size
            && below - g.y1 >= 0.2 * size;
        if labels.is_empty() && tail.is_none() && !stands_alone {
            continue;
        }
        let ink = body.iter().fold(Rect::EMPTY, |r, &i| r.union(&rows[i].bbox));
        let label = match (labels.as_slice(), tail) {
            ([one], _) => Some((rows[*one].text.clone(), rows[*one].bbox)),
            ([], Some(i)) => rows[i].tail.as_ref().map(|(t, x)| (t.clone(), Rect::new(*x, rows[i].bbox.y0, rows[i].bbox.x1, rows[i].bbox.y1))),
            _ => None,
        };
        let mut bbox = Rect::new(
            ink.x0 - 0.35 * size,
            (ink.y0 - 0.8 * size).max(above + 0.3).min(ink.y0 - 0.5),
            ink.x1 + 0.35 * size,
            (ink.y1 + 0.8 * size).min(below - 0.3).max(ink.y1 + 0.5),
        );
        if let Some((_, at)) = &label {
            if body.iter().any(|&i| rows[i].bbox.y1 > at.y0 + 1.0 && rows[i].bbox.y0 < at.y1 - 1.0) {
                bbox.x1 = bbox.x1.min(at.x0 - 2.0);
            } else {
                bbox.y1 = bbox.y1.min(at.y0 - 0.5);
            }
        } else {
            bbox = labels.iter().fold(bbox, |r, &i| r.union(&rows[i].bbox));
        }
        if bbox.width() <= 1.0 || bbox.height() <= 1.0 {
            continue;
        }
        let single = label.is_some();
        let (body, labels) = if single { (body, labels) } else { (g.rows.clone(), Vec::new()) };
        out.push(Formula { bbox, number: label.map(|(t, _)| t), rows: body, labels });
    }
    out
}

pub(crate) fn join_radicals(lines: Vec<Line>) -> Vec<Line> {
    if lines.len() > MOST_ROWS || !lines.iter().any(radical) {
        return lines;
    }
    let mut slots: Vec<Option<Line>> = lines.into_iter().map(Some).collect();
    for k in 0..slots.len() {
        let Some(mark) = slots[k].as_ref().filter(|l| radical(l)).map(|l| l.bbox) else { continue };
        let near = |j: usize, right: bool| {
            slots[j].as_ref().filter(|_| j != k).is_some_and(|l| {
                let gap = if right { l.bbox.x0 - mark.x1 } else { mark.x0 - l.bbox.x1 };
                gap > -0.15 * l.size && gap < 0.4 * l.size && l.bbox.y0 < mark.y1 + 0.3 * l.size && l.bbox.y1 > mark.y1 - 0.1 * l.size && l.bbox.y1 - mark.y1 < 1.6 * l.size
            })
        };
        let Some(right) = (0..slots.len()).find(|&j| near(j, true)) else { continue };
        let foot = slots[right].as_ref().map_or(0.0, |l| l.bbox.y1);
        let left = (0..slots.len()).find(|&j| j != right && near(j, false) && slots[j].as_ref().is_some_and(|l| (l.bbox.y1 - foot).abs() < 0.35 * l.size));
        let Some(mut whole) = slots[left.unwrap_or(k)].take() else { continue };
        for j in [k, right] {
            let Some(mut next) = slots[j].take() else { continue };
            whole.spans.append(&mut next.spans);
            whole.text.push_str(&next.text);
            whole.bbox = whole.bbox.union(&next.bbox);
            whole.size = whole.size.max(next.size);
            whole.bold &= next.bold;
            whole.order = whole.order.min(next.order);
            whole.chars.append(&mut next.chars);
        }
        slots[left.unwrap_or(right)] = Some(whole);
    }
    slots.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(x0: f32, y0: f32, x1: f32, text: &str) -> Row {
        let ink = text.chars().filter(|c| !c.is_whitespace()).count();
        let words = text.split(|c: char| !c.is_ascii_alphabetic()).filter(|w| w.len() >= 2 && !FUNCTIONS.contains(&w.to_ascii_lowercase().as_str())).count();
        let bbox = Rect::new(x0, y0, x1, y0 + 10.0);
        let tail = trailing_number(text).map(|t| (t.to_string(), x1 - 15.0));
        Row { bbox, top: y0, bottom: y0 + 10.0, size: 10.0, words, math: text.chars().filter(|c| math(*c)).count(), ink, text: text.to_string(), tail, plain: false }
    }

    fn paragraph(x: f32, y: f32) -> Vec<Row> {
        (0..4).map(|k| row(x, y + 11.0 * k as f32, x + 243.0, "the mapping between the source position and image position is given")).collect()
    }

    #[test]
    fn numbers_at_the_edge_are_told_from_citations_and_years() {
        for text in ["(1)", "(19)", "(3.12)", "(A1)", "(A.2)", "(12b)"] {
            assert!(equation_number(text), "{text}");
        }
        for text in ["(2024)", "()", "(a)", "(i)", "1)", "(1", "(1, 2)", "(1.2.3)", "(é)"] {
            assert!(!equation_number(text), "{text}");
        }
        assert_eq!(trailing_number("x = y, (18)"), Some("(18)"));
        assert_eq!(trailing_number("f(2)"), None);
        assert_eq!(trailing_number("(18)"), None);
    }

    #[test]
    fn a_stacked_fraction_is_one_formula_and_its_number_stays_out_of_it() {
        let mut rows = paragraph(42.0, 100.0);
        rows.push(row(42.0, 166.0, 70.0, "𝐴 ="));
        rows.push(row(75.0, 160.0, 90.0, "𝜕𝛽"));
        rows.push(row(75.0, 173.0, 90.0, "𝜕𝜃"));
        rows.push(row(95.0, 166.0, 130.0, "= 𝛿 − Ψ,"));
        rows.push(row(275.0, 166.0, 285.0, "(2)"));
        rows.extend(paragraph(42.0, 200.0));
        let found = find(&rows);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].number.as_deref(), Some("(2)"));
        assert_eq!(found[0].rows.len(), 4);
        assert_eq!(found[0].labels, [8]);
        let b = found[0].bbox;
        assert!(b.x1 < 275.0 && b.y0 >= 143.0 && b.y0 < 160.0 && b.y1 > 183.0 && b.y1 <= 200.0, "{b:?}");
    }

    #[test]
    fn a_number_under_a_long_formula_belongs_to_it() {
        let mut rows = paragraph(42.0, 100.0);
        rows.push(row(42.0, 160.0, 280.0, "𝜅 = −∫ [𝐷 + 𝛾] 𝑑𝜃 + 𝜅,"));
        rows.push(row(270.0, 180.0, 285.0, "(11)"));
        rows.extend(paragraph(42.0, 205.0));
        let found = find(&rows);
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].number.as_deref(), Some("(11)"));
        assert!(found[0].bbox.y1 < 180.0);
    }

    #[test]
    fn math_inside_a_sentence_and_numbers_in_a_table_stay_text() {
        let mut rows = paragraph(42.0, 100.0);
        rows.push(row(42.0, 144.0, 285.0, "where the value of 𝑘 = 𝑘 + 𝑘 is given and used in the text (3)"));
        rows.push(row(120.0, 146.0, 128.0, "√"));
        rows.push(row(42.0, 170.0, 60.0, "4–5"));
        rows.push(row(80.0, 170.0, 130.0, "0.25 0.10"));
        rows.extend(paragraph(42.0, 200.0));
        assert!(find(&rows).is_empty());
    }

    #[test]
    fn two_columns_keep_their_own_formulas() {
        let mut rows = paragraph(42.0, 100.0);
        rows.extend(paragraph(305.0, 100.0));
        rows.push(row(42.0, 160.0, 100.0, "𝛽 = 𝜃 − 𝛼,"));
        rows.push(row(275.0, 160.0, 285.0, "(1)"));
        rows.push(row(305.0, 160.0, 370.0, "𝛾 = 𝛾 + 𝑖𝛾,"));
        rows.push(row(538.0, 160.0, 548.0, "(5)"));
        rows.extend(paragraph(42.0, 185.0));
        rows.extend(paragraph(305.0, 185.0));
        let found = find(&rows);
        let numbers: Vec<_> = found.iter().filter_map(|f| f.number.as_deref()).collect();
        assert_eq!(numbers, ["(1)", "(5)"]);
        assert!(found[0].bbox.x1 < 275.0 && found[1].bbox.x0 > 300.0);
    }
}
