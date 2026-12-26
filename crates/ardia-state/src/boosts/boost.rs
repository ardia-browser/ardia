use super::colors::BoostColors;
use super::number::number;
use super::text_case::BoostCase;
use serde_json::{Map, Value};

pub const BOOST_SIZES: [u32; 5] = [90, 100, 110, 125, 150];

pub const BOOST_FONTS: [&str; 20] = [
    "Helvetica Neue",
    "Avenir",
    "Futura",
    "DIN Alternate",
    "Arial Rounded MT Bold",
    "PT Mono",
    "Courier",
    "Times New Roman",
    "Charter",
    "Baskerville",
    "Hoefler Text",
    "Palatino",
    "Chalkboard",
    "SignPainter",
    "Snell Roundhand",
    "Papyrus",
    "Apple Chancery",
    "Luminari",
    "Wingdings",
    "SF Pro",
];

#[derive(Clone, Debug, PartialEq)]
pub struct Boost {
    pub id: String,
    pub name: String,
    pub author: String,
    pub domain: String,
    pub subdomains: bool,
    pub enabled: bool,
    pub colors: Option<BoostColors>,
    pub font: Option<String>,
    pub size: u32,
    pub text_case: BoostCase,
    pub zaps: Vec<String>,
    pub css: String,
    pub js: String,
    pub modified: f64,
}

impl Boost {
    pub fn blank(id: String, domain: &str, modified: f64) -> Boost {
        Boost {
            id,
            name: domain.to_owned(),
            author: String::new(),
            domain: domain.to_owned(),
            subdomains: false,
            enabled: true,
            colors: None,
            font: None,
            size: 100,
            text_case: BoostCase::None,
            zaps: Vec::new(),
            css: String::new(),
            js: String::new(),
            modified,
        }
    }

    pub fn create(host: &str, modified: f64) -> Boost {
        Boost::blank(
            new_boost_id(),
            &super::matching::boost_domain(host),
            modified,
        )
    }

    pub fn imported(shared: &Boost, host: Option<&str>, modified: f64) -> Boost {
        Boost {
            id: new_boost_id(),
            domain: host.map_or_else(|| shared.domain.clone(), super::matching::boost_domain),
            enabled: true,
            js: String::new(),
            modified,
            ..shared.clone()
        }
    }

    pub fn duplicate(&self, modified: f64) -> Boost {
        Boost {
            id: new_boost_id(),
            modified,
            ..self.clone()
        }
    }

    pub fn fields(&self) -> Map<String, Value> {
        let mut fields = Map::new();
        fields.insert("name".into(), self.name.clone().into());
        fields.insert("author".into(), self.author.clone().into());
        fields.insert("domain".into(), self.domain.clone().into());
        fields.insert("subdomains".into(), self.subdomains.into());
        fields.insert("enabled".into(), self.enabled.into());
        fields.insert(
            "colors".into(),
            self.colors
                .as_ref()
                .map_or(Value::Null, BoostColors::to_value),
        );
        fields.insert("font".into(), self.font.clone().into());
        fields.insert("size".into(), self.size.into());
        fields.insert("textCase".into(), self.text_case.as_str().into());
        fields.insert("zaps".into(), self.zaps.clone().into());
        fields.insert("css".into(), self.css.clone().into());
        fields.insert("js".into(), self.js.clone().into());
        fields.insert("modified".into(), number(self.modified));
        fields
    }

    pub fn to_value(&self) -> Value {
        let mut all = Map::new();
        all.insert("id".into(), self.id.clone().into());
        all.extend(self.fields());
        Value::Object(all)
    }

    pub fn without_id(&self) -> Value {
        Value::Object(self.fields())
    }
}

pub fn new_boost_id() -> String {
    uuid::Uuid::new_v4().simple().to_string()
}
