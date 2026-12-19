use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MigrationDeadline {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

impl MigrationDeadline {
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts = text.split('-');
        let (year, month, day) = (parts.next()?, parts.next()?, parts.next()?);
        if parts.next().is_some() || year.len() != 4 || month.len() != 2 || day.len() != 2 {
            return None;
        }
        let deadline = MigrationDeadline {
            year: year.parse().ok()?,
            month: month.parse().ok()?,
            day: day.parse().ok()?,
        };
        let days_in_month = match deadline.month {
            1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
            4 | 6 | 9 | 11 => 30,
            2 if deadline.year % 4 == 0
                && (deadline.year % 100 != 0 || deadline.year % 400 == 0) =>
            {
                29
            }
            2 => 28,
            _ => return None,
        };
        (1..=days_in_month)
            .contains(&deadline.day)
            .then_some(deadline)
    }
}

pub const BANNER_TEXT_LIMIT: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BannerColors {
    pub fill: RgbaColor,
    pub badge_top: RgbaColor,
    pub badge_bottom: RgbaColor,
    pub badge_seam: RgbaColor,
    pub text: RgbaColor,
    pub unit: RgbaColor,
    pub detail: RgbaColor,
    pub link: RgbaColor,
    pub button: RgbaColor,
    pub button_text: RgbaColor,
}

impl Default for BannerColors {
    fn default() -> Self {
        BannerColors {
            fill: RgbaColor::hex(0x3A3D44),
            badge_top: RgbaColor::hex(0x2A2C31),
            badge_bottom: RgbaColor::hex(0x1F2125),
            badge_seam: RgbaColor::hex(0x18191C),
            text: RgbaColor::WHITE,
            unit: RgbaColor::hexa(0xFFFFFFB3),
            detail: RgbaColor::hexa(0xFFFFFFB3),
            link: RgbaColor::hexa(0xFFFFFFE6),
            button: RgbaColor::WHITE,
            button_text: RgbaColor::hex(0x141414),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MigrationBanner {
    pub until: Option<MigrationDeadline>,
    pub title: String,
    pub title_one_day: Option<String>,
    pub detail: Option<String>,
    pub unit: Option<String>,
    pub unit_one_day: Option<String>,
    pub button: Option<String>,
    pub colors: BannerColors,
}

const BANNER_KEYS: [&str; 8] = [
    "until",
    "title",
    "titleOneDay",
    "detail",
    "unit",
    "unitOneDay",
    "button",
    "colors",
];

const BANNER_COLOR_KEYS: [&str; 10] = [
    "fill",
    "badgeTop",
    "badgeBottom",
    "badgeSeam",
    "text",
    "unit",
    "detail",
    "link",
    "button",
    "buttonText",
];

impl MigrationBanner {
    pub fn parse(fields: &Map<String, Value>) -> Result<Self, String> {
        if let Some(key) = fields
            .keys()
            .find(|key| !BANNER_KEYS.contains(&key.as_str()))
        {
            return Err(format!("{key} is not one of {}", BANNER_KEYS.join(", ")));
        }
        let text = |key: &str| -> Result<Option<String>, String> {
            match fields.get(key) {
                None => Ok(None),
                Some(Value::String(text))
                    if !text.trim().is_empty() && text.chars().count() <= BANNER_TEXT_LIMIT =>
                {
                    Ok(Some(text.clone()))
                }
                Some(_) => Err(format!("{key} must be 1 to {BANNER_TEXT_LIMIT} characters")),
            }
        };
        let until = match fields.get("until") {
            None => None,
            Some(value) => Some(
                value
                    .as_str()
                    .and_then(MigrationDeadline::parse)
                    .ok_or_else(|| "until must be a YYYY-MM-DD date".to_owned())?,
            ),
        };
        let title = text("title")?.ok_or_else(|| "title is required".to_owned())?;
        let mut colors = BannerColors::default();
        if let Some(value) = fields.get("colors") {
            let block = value
                .as_object()
                .ok_or_else(|| "colors must be an object".to_owned())?;
            for (key, value) in block {
                let slot = match key.as_str() {
                    "fill" => &mut colors.fill,
                    "badgeTop" => &mut colors.badge_top,
                    "badgeBottom" => &mut colors.badge_bottom,
                    "badgeSeam" => &mut colors.badge_seam,
                    "text" => &mut colors.text,
                    "unit" => &mut colors.unit,
                    "detail" => &mut colors.detail,
                    "link" => &mut colors.link,
                    "button" => &mut colors.button,
                    "buttonText" => &mut colors.button_text,
                    _ => {
                        return Err(format!(
                            "colors.{key} is not one of {}",
                            BANNER_COLOR_KEYS.join(", ")
                        ));
                    }
                };
                *slot = value
                    .as_str()
                    .and_then(RgbaColor::parse)
                    .ok_or_else(|| format!("colors.{key} must be a color"))?;
            }
        }
        Ok(MigrationBanner {
            until,
            title,
            title_one_day: text("titleOneDay")?,
            detail: text("detail")?,
            unit: text("unit")?,
            unit_one_day: text("unitOneDay")?,
            button: text("button")?,
            colors,
        })
    }
}

pub fn migration_banner() -> Option<MigrationBanner> {
    with_look(|look| look.and_then(|l| l.migration_banner.clone()))
}
