use ardia_state::downloads::{Download, DownloadState};
use chrono::{Datelike, Local, TimeZone, Timelike};

use crate::library::days::calendar_days_between;
use crate::pages::downloads::{awaits_keep, danger_warning};

const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
const STEP: f64 = 1000.0;
const MINUTE: i64 = 60_000;
const HOUR: i64 = 60 * MINUTE;
const DAY: i64 = 24 * HOUR;
pub const ELLIPSIS: char = '\u{2026}';
const SAFE_PREFIX: usize = 6;
const KEPT_MAX: usize = 16;
const SHORT_MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

pub fn grouped(whole: u64) -> String {
    let digits = whole.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

fn whole(value: f64) -> String {
    grouped(value.max(0.0).round() as u64)
}

fn tenths(value: f64) -> String {
    let rounded = (value * 10.0).round() / 10.0;
    if rounded.fract() == 0.0 {
        whole(rounded)
    } else {
        format!("{rounded:.1}")
    }
}

pub fn byte_size(bytes: f64) -> String {
    let mut value = if bytes.is_finite() {
        bytes.max(0.0)
    } else {
        0.0
    };
    let mut unit = 0;
    while value >= STEP && unit < UNITS.len() - 1 {
        value /= STEP;
        unit += 1;
    }
    let number = if unit > 0 && value < 10.0 {
        tenths(value)
    } else {
        whole(value)
    };
    format!("{number} {}", UNITS[unit])
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Secondary,
    Destructive,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DownloadLine {
    pub text: String,
    pub tone: Tone,
}

impl DownloadLine {
    fn quiet(text: impl Into<String>) -> DownloadLine {
        DownloadLine {
            text: text.into(),
            tone: Tone::Secondary,
        }
    }

    fn loud(text: impl Into<String>) -> DownloadLine {
        DownloadLine {
            text: text.into(),
            tone: Tone::Destructive,
        }
    }
}

pub fn download_line(download: &Download, exists: bool) -> DownloadLine {
    if awaits_keep(download) {
        return DownloadLine::loud(danger_warning(download));
    }
    match download.state {
        DownloadState::Failed => DownloadLine::loud("Failed"),
        DownloadState::Cancelled => DownloadLine::quiet("Cancelled"),
        DownloadState::Finished if exists => {
            DownloadLine::quiet(byte_size(if download.total > 0.0 {
                download.total
            } else {
                download.received
            }))
        }
        DownloadState::Finished => DownloadLine::quiet("Deleted"),
        DownloadState::Downloading if download.paused => DownloadLine::quiet("Paused"),
        DownloadState::Downloading if download.total > 0.0 => {
            let share = (download.received / download.total).clamp(0.0, 1.0);
            DownloadLine::quiet(format!("{}%", whole(share * 100.0)))
        }
        DownloadState::Downloading => DownloadLine::quiet(byte_size(download.received)),
    }
}

pub fn tab_count(count: usize) -> String {
    let noun = if count == 1 { "Tab" } else { "Tabs" };
    format!("{} {noun}", grouped(count as u64))
}

fn month_day<Tz: TimeZone>(at: i64, zone: &Tz) -> String {
    match zone.timestamp_millis_opt(at).earliest() {
        Some(when) => format!("{} {}", SHORT_MONTHS[when.month0() as usize], when.day()),
        None => String::new(),
    }
}

pub fn when_long(at: i64, now: i64) -> String {
    when_long_in(at, now, &Local)
}

pub fn when_long_in<Tz: TimeZone>(at: i64, now: i64, zone: &Tz) -> String {
    let Some(when) = zone.timestamp_millis_opt(at).earliest() else {
        return String::new();
    };
    let days = calendar_days_between(at, now, zone);
    let date = match days {
        0 => "Today".to_owned(),
        1 => "Yesterday".to_owned(),
        _ => {
            let this_year = zone
                .timestamp_millis_opt(now)
                .earliest()
                .is_some_and(|today| today.year() == when.year());
            let month = SHORT_MONTHS[when.month0() as usize];
            if this_year {
                format!("{month} {}", when.day())
            } else {
                format!("{month} {}, {}", when.day(), when.year())
            }
        }
    };
    let (pm, hour) = when.hour12();
    format!(
        "{date} at {hour}:{:02}\u{202f}{}",
        when.minute(),
        if pm { "PM" } else { "AM" }
    )
}

pub fn visit_count(n: u32) -> String {
    format!(
        "{} {}",
        grouped(u64::from(n)),
        if n == 1 { "time" } else { "times" }
    )
}

pub fn short_ago(at: i64, now: i64, compact: bool) -> String {
    short_ago_in(at, now, compact, &Local)
}

pub fn short_ago_in<Tz: TimeZone>(at: i64, now: i64, compact: bool, zone: &Tz) -> String {
    let elapsed = now.saturating_sub(at).max(0);
    if compact {
        return compact_ago(elapsed, at, now, zone);
    }
    if elapsed < MINUTE {
        return "Just now".into();
    }
    if elapsed < HOUR {
        return format!("{} min ago", grouped((elapsed / MINUTE) as u64));
    }
    if elapsed < DAY {
        return format!("{} hr ago", grouped((elapsed / HOUR) as u64));
    }
    let days = calendar_days_between(at, now, zone);
    if days <= 1 {
        "Yesterday".into()
    } else if days < 7 {
        format!("{} days ago", grouped(days as u64))
    } else {
        month_day(at, zone)
    }
}

fn compact_ago<Tz: TimeZone>(elapsed: i64, at: i64, now: i64, zone: &Tz) -> String {
    if elapsed < MINUTE {
        return "now".into();
    }
    if elapsed < HOUR {
        return format!("{}m", elapsed / MINUTE);
    }
    if elapsed < DAY {
        return format!("{}h", elapsed / HOUR);
    }
    let days = calendar_days_between(at, now, zone).max(1);
    if days < 7 {
        format!("{days}d")
    } else {
        month_day(at, zone)
    }
}

fn left_count(seconds: f64) -> (u64, &'static str, &'static str) {
    let seconds = if seconds.is_finite() {
        seconds.max(0.0)
    } else {
        0.0
    };
    if seconds < 60.0 {
        (seconds.round().max(1.0) as u64, "sec", "s")
    } else if seconds < 3600.0 {
        ((seconds / 60.0).round() as u64, "min", "m")
    } else {
        ((seconds / 3600.0).round() as u64, "hr", "h")
    }
}

pub fn time_left(seconds: f64, compact: bool) -> String {
    let (count, long, short) = left_count(seconds);
    if compact {
        format!("{}{short} left", grouped(count))
    } else {
        format!("{} {long} left", grouped(count))
    }
}

pub fn preview_line_choices(download: &Download, exists: bool, now: i64) -> (Tone, Vec<String>) {
    let line = download_line(download, exists);
    let lone = |line: DownloadLine| (line.tone, vec![line.text]);
    if download.state == DownloadState::Finished {
        let Some(start) = download.start_time.filter(|start| *start > 0.0) else {
            return lone(line);
        };
        let at = start as i64;
        return (
            line.tone,
            vec![
                format!("{} · {}", line.text, short_ago(at, now, false)),
                format!("{} · {}", line.text, short_ago(at, now, true)),
                short_ago(at, now, true),
            ],
        );
    }
    if download.state != DownloadState::Downloading || awaits_keep(download) || download.paused {
        return lone(line);
    }
    if download.speed > 0.0 && download.total > download.received {
        let seconds = (download.total - download.received) / download.speed;
        return (
            line.tone,
            vec![
                format!("{} · {}", line.text, time_left(seconds, false)),
                format!("{} · {}", line.text, time_left(seconds, true)),
                line.text,
            ],
        );
    }
    lone(line)
}

pub fn first_that_fits(texts: &[String], room: f32, width_of: impl Fn(&str) -> f32) -> &str {
    texts
        .iter()
        .find(|text| width_of(text) <= room)
        .or(texts.last())
        .map_or("", String::as_str)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NameFit {
    pub head: String,
    pub kept: String,
}

impl NameFit {
    fn whole(name: &str) -> NameFit {
        NameFit {
            head: name.to_owned(),
            kept: String::new(),
        }
    }
}

fn shared_prefix(a: &[char], b: &[char]) -> usize {
    a.iter().zip(b).take_while(|(x, y)| x == y).count()
}

fn shared_suffix(a: &[char], b: &[char]) -> usize {
    a.iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count()
}

fn word_break(c: char) -> bool {
    c.is_whitespace() || c == '_' || c == '-'
}

fn word_or_dot_break(c: char) -> bool {
    word_break(c) || c == '.'
}

fn split_chars(name: &[char], siblings: &[Vec<char>]) -> Option<usize> {
    let shared = siblings
        .iter()
        .filter(|other| other.as_slice() != name)
        .map(|other| shared_prefix(name, other))
        .max()
        .unwrap_or(0);
    if shared <= SAFE_PREFIX || shared >= name.len() {
        return None;
    }
    for breaks in [word_break as fn(char) -> bool, word_or_dot_break] {
        let mut word = shared;
        while word > 0 && !breaks(name[word]) {
            word -= 1;
        }
        let cut = if name[word] == '.' { word + 1 } else { word };
        if word > 0 && name.len() - cut <= KEPT_MAX {
            return Some(cut);
        }
    }
    None
}

fn chars_of(siblings: &[&str]) -> Vec<Vec<char>> {
    siblings
        .iter()
        .map(|other| other.chars().collect())
        .collect()
}

pub fn split_name(name: &str, siblings: &[&str]) -> NameFit {
    let chars: Vec<char> = name.chars().collect();
    match split_chars(&chars, &chars_of(siblings)) {
        Some(cut) => NameFit {
            head: chars[..cut].iter().collect(),
            kept: chars[cut..].iter().collect(),
        },
        None => NameFit::whole(name),
    }
}

pub fn fit_name(
    name: &str,
    siblings: &[&str],
    room: f32,
    width_of: impl Fn(&str) -> f32,
    head_min: f32,
) -> NameFit {
    if width_of(name) <= room {
        return NameFit::whole(name);
    }
    let split = split_name(name, siblings);
    if split.kept.is_empty() {
        return NameFit::whole(name);
    }
    if width_of(&split.kept) + head_min <= room {
        return split;
    }
    let tail = format!("{ELLIPSIS}{}", split.kept);
    if width_of(&tail) <= room {
        return NameFit {
            head: String::new(),
            kept: tail,
        };
    }
    let chars: Vec<char> = name.chars().collect();
    let others = chars_of(siblings);
    let cut = chars.len() - split.kept.chars().count();
    let closest = others
        .iter()
        .filter(|other| other.as_slice() != chars.as_slice())
        .fold((None::<&Vec<char>>, 0), |best, other| {
            let shared = shared_prefix(&chars, other);
            if shared > best.1 {
                (Some(other), shared)
            } else {
                best
            }
        })
        .0;
    let suffix = closest.map_or(0, |other| shared_suffix(&chars, other));
    let end = (cut + 1).max(chars.len().saturating_sub(suffix));
    let dot = chars.iter().rposition(|c| *c == '.');
    let extension: String = match dot {
        Some(dot) if dot >= end => chars[dot..].iter().collect(),
        _ => String::new(),
    };
    let run: String = chars[cut..end.min(chars.len())].iter().collect();
    let run = run.trim_end_matches(|c: char| word_or_dot_break(c));
    let kept = if extension.is_empty() {
        format!("{ELLIPSIS}{run}")
    } else {
        format!("{ELLIPSIS}{run}{ELLIPSIS}{extension}")
    };
    NameFit {
        head: String::new(),
        kept,
    }
}

pub fn extension_of(name: &str) -> &str {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    match base.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < base.len() => &base[dot + 1..],
        _ => "",
    }
}

fn kind_word(mime_type: &str, extension: &str) -> &'static str {
    let mime = mime_type.trim().to_ascii_lowercase();
    if mime.starts_with("image/") {
        "Image"
    } else if mime.starts_with("video/") {
        "Video"
    } else if mime.starts_with("audio/") {
        "Audio"
    } else if mime.starts_with("text/") {
        "Text"
    } else if mime.ends_with("pdf") {
        "Document"
    } else if ["zip", "x-tar", "gzip", "x-7z", "x-rar", "x-bzip2", "x-xz"]
        .iter()
        .any(|archive| mime.contains(archive))
    {
        "Archive"
    } else if mime.contains("apple-diskimage") || extension == "DMG" {
        "Disk Image"
    } else {
        "File"
    }
}

pub fn file_kind(filename: &str, mime_type: &str) -> String {
    let extension = match filename.rfind('.') {
        Some(dot) if dot > 0 && dot + 1 < filename.len() => filename[dot + 1..].to_uppercase(),
        _ => String::new(),
    };
    let word = kind_word(mime_type, &extension);
    if extension.is_empty() {
        word.to_owned()
    } else {
        format!("{extension} {word}")
    }
}

pub fn folder_label(path: &str) -> String {
    let cut = path.rfind(['/', '\\']).filter(|cut| *cut > 0);
    let folder = cut.map_or(path, |cut| &path[..cut]);
    for root in ["/Users/", "/home/"] {
        if let Some(rest) = folder.strip_prefix(root) {
            let after = rest.find('/').map_or("", |slash| &rest[slash..]);
            return format!("~{after}");
        }
    }
    folder.to_owned()
}

pub fn middle_truncated(name: &str, max_chars: usize) -> String {
    let chars: Vec<char> = name.chars().collect();
    if chars.len() <= max_chars || max_chars < 5 {
        return name.to_owned();
    }
    let extension = extension_of(name);
    let tail_len = if extension.is_empty() {
        (max_chars - 1) / 2
    } else {
        (extension.chars().count() + 1 + 3).min(max_chars - 2)
    };
    let head_len = max_chars - 1 - tail_len;
    let head: String = chars[..head_len].iter().collect();
    let tail: String = chars[chars.len() - tail_len..].iter().collect();
    format!("{}{ELLIPSIS}{}", head.trim_end(), tail.trim_start())
}

#[cfg(test)]
mod tests {

    #[test]
    fn long_dates_say_today_yesterday_or_the_date_with_the_clock() {
        let zone = chrono::Utc;
        let now = zone
            .with_ymd_and_hms(2026, 12, 7, 15, 0, 0)
            .unwrap()
            .timestamp_millis();
        let at = |y, m, d, h, min| {
            zone.with_ymd_and_hms(y, m, d, h, min, 0)
                .unwrap()
                .timestamp_millis()
        };
        assert_eq!(
            when_long_in(at(2026, 12, 7, 9, 5), now, &zone),
            "Today at 9:05\u{202f}AM"
        );
        assert_eq!(
            when_long_in(at(2026, 12, 6, 21, 30), now, &zone),
            "Yesterday at 9:30\u{202f}PM"
        );
        assert_eq!(
            when_long_in(at(2026, 3, 2, 12, 0), now, &zone),
            "Mar 2 at 12:00\u{202f}PM"
        );
        assert_eq!(
            when_long_in(at(2025, 3, 2, 0, 15), now, &zone),
            "Mar 2, 2025 at 12:15\u{202f}AM"
        );
        assert_eq!(visit_count(1), "1 time");
        assert_eq!(visit_count(1200), "1,200 times");
    }

    use super::*;
    use chrono::FixedOffset;

    const MINUTE_MS: i64 = 60_000;

    fn download(extra: impl FnOnce(&mut Download)) -> Download {
        let mut download = crate::library::items::sample_download("d");
        download.url = "https://dl.example/d".into();
        download.filename = "d.bin".into();
        download.path = "/d.bin".into();
        download.received = 2_100_000.0;
        download.total = 2_100_000.0;
        download.start_time = Some(1.0);
        extra(&mut download);
        download
    }

    fn body_width(text: &str) -> f32 {
        text.chars().count() as f32 * 7.0
    }

    fn small_width(text: &str) -> f32 {
        text.chars().count() as f32 * 6.2
    }

    fn name_room(sidebar: f32) -> f32 {
        sidebar - 88.0
    }

    const HEAD_MIN: f32 = 32.0;

    #[test]
    fn sizes_use_decimal_units_with_tenths_below_ten() {
        assert_eq!(byte_size(0.0), "0 B");
        assert_eq!(byte_size(999.0), "999 B");
        assert_eq!(byte_size(1000.0), "1 KB");
        assert_eq!(byte_size(2_100_000.0), "2.1 MB");
        assert_eq!(byte_size(439_000.0), "439 KB");
        assert_eq!(byte_size(12_345_000_000_000_000.0), "12,345 TB");
        assert_eq!(byte_size(-5.0), "0 B");
        assert_eq!(byte_size(f64::NAN), "0 B");
    }

    #[test]
    fn a_name_that_shares_no_long_prefix_stays_whole() {
        assert_eq!(
            split_name("quarterly-report-2026-Q3-final.pdf", &["installer.exe"]),
            NameFit::whole("quarterly-report-2026-Q3-final.pdf")
        );
        assert_eq!(
            split_name(
                "alvan-nee-ZCHj_2lJP00-unsplash.jpg",
                &["alvan-nee-brFsZ7qszSY-unsplash.jpg"]
            ),
            NameFit::whole("alvan-nee-ZCHj_2lJP00-unsplash.jpg")
        );
    }

    #[test]
    fn names_that_differ_near_their_end_keep_the_word_that_tells_them_apart() {
        let names = [
            "Screenshot 2026-11-16 at 10.42.17.png",
            "Screenshot 2026-11-16 at 10.42.58.png",
        ];
        assert_eq!(
            split_name(names[0], &names),
            NameFit {
                head: "Screenshot 2026-11-16 at".into(),
                kept: " 10.42.17.png".into()
            }
        );
        assert_eq!(split_name(names[1], &names).kept, " 10.42.58.png");
        let builds = [
            "ardia-nightly-2026-11-16-x86_64.dmg",
            "ardia-nightly-2026-11-16-arm64.dmg",
        ];
        assert_eq!(
            split_name(builds[0], &builds),
            NameFit {
                head: "ardia-nightly-2026-11-16".into(),
                kept: "-x86_64.dmg".into()
            }
        );
    }

    #[test]
    fn versions_apart_only_in_a_dotted_number_keep_that_number() {
        let names = [
            "Ardia-0.43.0-nightly.14-arm64.dmg",
            "Ardia-0.43.0-nightly.12-arm64.dmg",
            "Ardia-0.41.0-arm64.dmg",
        ];
        assert_eq!(
            split_name(names[0], &names),
            NameFit {
                head: "Ardia-0.43.0-nightly.".into(),
                kept: "14-arm64.dmg".into()
            }
        );
        assert_eq!(
            split_name(names[2], &names),
            NameFit {
                head: "Ardia-0.".into(),
                kept: "41.0-arm64.dmg".into()
            }
        );
    }

    #[test]
    fn a_differing_tail_too_long_to_keep_falls_back_to_the_whole_name() {
        let names = [
            "project-proposal-final-version-for-review.pdf",
            "project-proposal-draft-version-for-review.pdf",
        ];
        assert_eq!(split_name(names[0], &names), NameFit::whole(names[0]));
    }

    #[test]
    fn similar_names_stay_apart_at_160_190_and_240_point_sidebars() {
        let names = [
            "Ardia-0.43.0-nightly.14-arm64.dmg",
            "Ardia-0.43.0-nightly.12-arm64.dmg",
            "sunset-timelapse.mov",
        ];
        let fit = |sidebar: f32, index: usize| {
            fit_name(
                names[index],
                &names,
                name_room(sidebar),
                body_width,
                HEAD_MIN,
            )
        };
        assert_eq!(
            fit(240.0, 0),
            NameFit {
                head: "Ardia-0.43.0-nightly.".into(),
                kept: "14-arm64.dmg".into()
            }
        );
        assert_eq!(fit(190.0, 0).kept, "\u{2026}14-arm64.dmg");
        assert_eq!(fit(190.0, 1).kept, "\u{2026}12-arm64.dmg");
        assert_eq!(fit(160.0, 0).kept, "\u{2026}14\u{2026}.dmg");
        assert_eq!(fit(160.0, 1).kept, "\u{2026}12\u{2026}.dmg");
        for sidebar in [160.0, 190.0, 240.0] {
            assert_ne!(fit(sidebar, 0), fit(sidebar, 1));
            assert!(body_width(&fit(sidebar, 0).kept) <= name_room(sidebar));
            assert_eq!(fit(sidebar, 2), NameFit::whole("sunset-timelapse.mov"));
        }
        assert_eq!(
            fit_name(
                "IMG_5013.jpg",
                &names,
                name_room(160.0),
                body_width,
                HEAD_MIN
            ),
            NameFit::whole("IMG_5013.jpg")
        );
    }

    #[test]
    fn the_meta_line_pairs_size_or_progress_with_a_short_time() {
        let now = 30 * MINUTE_MS + 1;
        let first = |d: &Download, exists| preview_line_choices(d, exists, now).1[0].clone();
        assert_eq!(first(&download(|_| {}), true), "2.1 MB · 30 min ago");
        assert_eq!(first(&download(|_| {}), false), "Deleted · 30 min ago");
        let running = download(|d| {
            d.state = DownloadState::Downloading;
            d.received = 25.0;
            d.total = 100.0;
            d.speed = 25.0;
        });
        assert_eq!(first(&running, true), "25% · 3 sec left");
        let paused = download(|d| {
            d.state = DownloadState::Downloading;
            d.paused = true;
            d.received = 25.0;
            d.total = 100.0;
        });
        assert_eq!(first(&paused, true), "Paused");
        let held = download(|d| {
            d.state = DownloadState::Downloading;
            d.dangerous = Some(true);
            d.url = "http://x/y".into();
        });
        assert_eq!(preview_line_choices(&held, true, now).0, Tone::Destructive);
    }

    #[test]
    fn the_meta_line_shortens_its_time_then_drops_the_size() {
        let now = 2 * 24 * 60 * MINUTE_MS + 1;
        let small = download(|d| {
            d.received = 439_000.0;
            d.total = 439_000.0;
        });
        let choices = preview_line_choices(&small, true, now).1;
        assert_eq!(choices, ["439 KB · 2 days ago", "439 KB · 2d", "2d"]);
        assert_eq!(
            first_that_fits(&choices, name_room(240.0), small_width),
            "439 KB · 2 days ago"
        );
        assert_eq!(
            first_that_fits(&choices, name_room(190.0), small_width),
            "439 KB · 2d"
        );
        for sidebar in [160.0, 190.0, 240.0] {
            let room = name_room(sidebar);
            assert!(small_width(first_that_fits(&choices, room, small_width)) <= room);
        }
        let running = download(|d| {
            d.state = DownloadState::Downloading;
            d.received = 25.0;
            d.total = 100.0;
            d.speed = 25.0;
        });
        assert_eq!(
            preview_line_choices(&running, true, now).1,
            ["25% · 3 sec left", "25% · 3s left", "25%"]
        );
        let failed = download(|d| d.state = DownloadState::Failed);
        assert_eq!(preview_line_choices(&failed, true, now).1, ["Failed"]);
        assert_eq!(short_ago(1, 1 + 5 * 60 * MINUTE_MS, true), "5h");
    }

    #[test]
    fn short_times_read_like_the_sidebars() {
        let at = 1_793_000_000_000;
        assert_eq!(short_ago(at, at + 30_000, false), "Just now");
        assert_eq!(short_ago(at, at + 3 * 60 * MINUTE_MS, false), "3 hr ago");
        assert_eq!(short_ago(at, at - 10, false), "Just now");
    }

    #[test]
    fn yesterday_and_days_ago_count_calendar_days() {
        let zone = FixedOffset::west_opt(5 * 3600).expect("an offset");
        let local = |day: u32, hour: u32| {
            zone.with_ymd_and_hms(2026, 11, day, hour, 0, 0)
                .single()
                .expect("a time")
                .timestamp_millis()
        };
        assert_eq!(
            short_ago_in(local(10, 9), local(11, 20), false, &zone),
            "Yesterday"
        );
        assert_eq!(
            short_ago_in(local(10, 22), local(12, 8), false, &zone),
            "2 days ago"
        );
        assert_eq!(short_ago_in(local(10, 22), local(12, 8), true, &zone), "2d");
        assert_eq!(
            short_ago_in(local(6, 12), local(10, 12), false, &zone),
            "4 days ago"
        );
        assert_eq!(
            short_ago_in(local(10, 23), local(11, 1), false, &zone),
            "2 hr ago"
        );
        assert_eq!(
            short_ago_in(local(1, 12), local(20, 12), false, &zone),
            "Nov 1"
        );
    }

    #[test]
    fn download_lines_read_plainly() {
        assert_eq!(download_line(&download(|_| {}), true).text, "2.1 MB");
        assert_eq!(download_line(&download(|_| {}), false).text, "Deleted");
        let failed = download(|d| d.state = DownloadState::Failed);
        assert_eq!(download_line(&failed, true), DownloadLine::loud("Failed"));
        let cancelled = download(|d| d.state = DownloadState::Cancelled);
        assert_eq!(download_line(&cancelled, true).text, "Cancelled");
        let unknown_size = download(|d| {
            d.state = DownloadState::Downloading;
            d.total = 0.0;
            d.received = 1500.0;
        });
        assert_eq!(download_line(&unknown_size, true).text, "1.5 KB");
        let over = download(|d| {
            d.state = DownloadState::Downloading;
            d.total = 10.0;
            d.received = 20.0;
        });
        assert_eq!(download_line(&over, true).text, "100%");
    }

    #[test]
    fn time_left_rounds_to_the_largest_unit() {
        assert_eq!(time_left(0.2, false), "1 sec left");
        assert_eq!(time_left(90.0, false), "2 min left");
        assert_eq!(time_left(7200.0, true), "2h left");
        assert_eq!(time_left(f64::INFINITY, false), "1 sec left");
    }

    #[test]
    fn kinds_name_the_extension_and_the_family() {
        assert_eq!(file_kind("photo.png", "image/png"), "PNG Image");
        assert_eq!(file_kind("talk.mp4", "video/mp4"), "MP4 Video");
        assert_eq!(file_kind("report.pdf", "application/pdf"), "PDF Document");
        assert_eq!(file_kind("a.zip", "application/zip"), "ZIP Archive");
        assert_eq!(file_kind("Ardia.dmg", ""), "DMG Disk Image");
        assert_eq!(file_kind("README", ""), "File");
        assert_eq!(file_kind(".bashrc", ""), "File");
    }

    #[test]
    fn folders_shorten_the_home_folder() {
        assert_eq!(folder_label("/Users/me/Downloads/a.png"), "~/Downloads");
        assert_eq!(folder_label("/home/me/a.png"), "~");
        assert_eq!(folder_label("/Volumes/Disk/a.png"), "/Volumes/Disk");
    }

    #[test]
    fn tab_counts_are_singular_for_one() {
        assert_eq!(tab_count(1), "1 Tab");
        assert_eq!(tab_count(0), "0 Tabs");
        assert_eq!(tab_count(1200), "1,200 Tabs");
    }

    #[test]
    fn middle_truncation_keeps_the_real_extension() {
        let cut = middle_truncated("a-very-long-holiday-photo-from-the-beach.jpeg", 20);
        assert!(cut.ends_with(".jpeg"), "{cut}");
        assert_eq!(cut.chars().count(), 20);
        assert!(cut.contains(ELLIPSIS));
        assert_eq!(middle_truncated("short.png", 20), "short.png");
        let plain = middle_truncated("abcdefghijklmnopqrstuvwxyz", 11);
        assert_eq!(plain, "abcde\u{2026}vwxyz");
    }
}
