use super::boost::BOOST_FONTS;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontFace {
    pub weight: String,
    pub data: String,
}

impl FontFace {
    pub fn is_saved_form(&self) -> bool {
        let digits = |text: &str| text.len() == 3 && text.bytes().all(|b| b.is_ascii_digit());
        let weight = match self.weight.split_once(' ') {
            Some((low, high)) => digits(low) && digits(high),
            None => digits(&self.weight),
        };
        weight
            && !self.data.is_empty()
            && self
                .data
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/')
    }
}

pub fn is_google_family(font: &str) -> bool {
    let mut bytes = font.bytes();
    bytes.next().is_some_and(|b| b.is_ascii_alphanumeric())
        && font.len() <= 60
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b' ' || b == b'-')
        && !BOOST_FONTS.contains(&font)
}

pub fn google_fonts() -> impl Iterator<Item = &'static str> {
    include_str!("google_fonts.txt").lines()
}

pub trait FontFaces {
    fn cached(&self, family: &str) -> Vec<FontFace>;
}

pub struct NoFonts;

impl FontFaces for NoFonts {
    fn cached(&self, _family: &str) -> Vec<FontFace> {
        Vec::new()
    }
}

pub fn faces_for(fonts: &dyn FontFaces, font: Option<&str>) -> Vec<FontFace> {
    font.filter(|font| is_google_family(font))
        .map_or_else(Vec::new, |font| fonts.cached(font))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn built_in_and_unsafe_names_are_not_google_families() {
        for name in ["Charter", "Bad\"Name", "a;}b", "", " Comic", "Comic;}Sans"] {
            assert!(!is_google_family(name), "{name}");
        }
        assert!(!is_google_family(&"x".repeat(61)));
        assert!(is_google_family(&"x".repeat(60)));
        assert!(is_google_family("Playfair Display"));
        assert!(is_google_family("Source Sans 3"));
    }

    #[test]
    fn saved_faces_must_look_like_what_a_download_writes() {
        let face = |weight: &str, data: &str| FontFace {
            weight: weight.into(),
            data: data.into(),
        };
        assert!(face("400", "d09GMgAB").is_saved_form());
        assert!(face("400 700", "d09GMgAB+/").is_saved_form());
        assert!(!face("40", "d09G").is_saved_form());
        assert!(!face("400  700", "d09G").is_saved_form());
        assert!(!face("400", "").is_saved_form());
        assert!(!face("400", "d09G\"").is_saved_form());
    }

    #[test]
    fn the_google_list_is_loaded_from_its_data_file() {
        let list: Vec<&str> = google_fonts().collect();
        assert_eq!(list.len(), 1835);
        assert_eq!(list[0], "Roboto");
        assert!(list.iter().all(|name| is_google_family(name)));
    }
}
