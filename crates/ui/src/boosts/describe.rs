use state::boosts::{Boost, BoostCase, EVERY_SITE, boost_domain};

pub fn plural(count: usize, word: &str) -> String {
    format!("{count} {word}{}", if count == 1 { "" } else { "s" })
}

pub fn site_line(domain: &str, subdomains: bool) -> String {
    let domain = boost_domain(domain);
    if domain == EVERY_SITE {
        "every site".to_owned()
    } else if subdomains {
        format!("{domain} and every subdomain")
    } else {
        format!("{domain} and www.{domain}")
    }
}

pub fn case_phrase(case: BoostCase) -> &'static str {
    match case {
        BoostCase::None => "",
        BoostCase::Lower => "lowercase",
        BoostCase::Upper => "UPPERCASE",
        BoostCase::Title => "Title Case",
    }
}

pub fn boost_changes(boost: &Boost) -> Vec<String> {
    let mut lines = Vec::new();
    if let Some(colors) = &boost.colors {
        lines.push(if colors.invert {
            "Recolours the page with inverted lightness".to_owned()
        } else {
            "Recolours the page".to_owned()
        });
    }
    if let Some(font) = &boost.font {
        lines.push(format!("Sets the font to {font}"));
    }
    if boost.size != 100 {
        lines.push(format!("Sets the page zoom to {}%", boost.size));
    }
    if boost.text_case != BoostCase::None {
        lines.push(format!("Shows text in {}", case_phrase(boost.text_case)));
    }
    if !boost.zaps.is_empty() {
        lines.push(format!("Hides {}", plural(boost.zaps.len(), "element")));
    }
    let css = boost.css.trim();
    if !css.is_empty() {
        lines.push(format!(
            "Adds {} of CSS",
            plural(css.split('\n').count(), "line")
        ));
    }
    if !boost.js.trim().is_empty() {
        lines.push("Runs JavaScript".to_owned());
    }
    lines
}

pub fn change_summary(boost: &Boost) -> String {
    let lines = boost_changes(boost);
    if lines.is_empty() {
        "No changes yet".to_owned()
    } else {
        lines.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use state::boosts::BoostColors;

    #[test]
    fn a_boost_says_what_it_changes_in_the_order_the_editor_shows_it() {
        let mut boost = Boost::create("news.example", 0.0);
        assert_eq!(change_summary(&boost), "No changes yet");
        boost.colors = Some(BoostColors {
            invert: true,
            ..BoostColors::default()
        });
        boost.font = Some("Georgia".into());
        boost.size = 125;
        boost.text_case = BoostCase::Title;
        boost.zaps = vec![".ad".into()];
        boost.css = "a {}\nb {}".into();
        boost.js = "run()".into();
        assert_eq!(
            boost_changes(&boost),
            [
                "Recolours the page with inverted lightness",
                "Sets the font to Georgia",
                "Sets the page zoom to 125%",
                "Shows text in Title Case",
                "Hides 1 element",
                "Adds 2 lines of CSS",
                "Runs JavaScript",
            ]
        );
    }

    #[test]
    fn site_lines_name_the_hosts_a_boost_covers() {
        assert_eq!(site_line("*", false), "every site");
        assert_eq!(
            site_line("news.example", false),
            "news.example and www.news.example"
        );
        assert_eq!(
            site_line("news.example", true),
            "news.example and every subdomain"
        );
    }
}
