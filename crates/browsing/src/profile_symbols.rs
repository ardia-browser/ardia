#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PickerSymbol {
    pub name: &'static str,
    pub title: &'static str,
}

impl PickerSymbol {
    #[must_use]
    pub const fn new(name: &'static str, title: &'static str) -> Self {
        PickerSymbol { name, title }
    }
}

pub const PROFILE_SYMBOLS: &[PickerSymbol] = &[
    PickerSymbol::new("house.fill", "Home"),
    PickerSymbol::new("briefcase.fill", "Work"),
    PickerSymbol::new("graduationcap.fill", "School"),
    PickerSymbol::new("chevron.left.forwardslash.chevron.right", "Code"),
    PickerSymbol::new("paintpalette.fill", "Art"),
    PickerSymbol::new("hammer.fill", "Projects"),
    PickerSymbol::new("book.closed.fill", "Reading"),
    PickerSymbol::new("music.note", "Music"),
    PickerSymbol::new("camera.fill", "Photos"),
    PickerSymbol::new("gamecontroller.fill", "Games"),
    PickerSymbol::new("cart.fill", "Shopping"),
    PickerSymbol::new("banknote.fill", "Finance"),
    PickerSymbol::new("airplane", "Travel"),
    PickerSymbol::new("figure.run", "Fitness"),
    PickerSymbol::new("cup.and.saucer.fill", "Café"),
    PickerSymbol::new("leaf.fill", "Nature"),
    PickerSymbol::new("pawprint.fill", "Pets"),
    PickerSymbol::new("heart.fill", "Personal"),
    PickerSymbol::new("star.fill", "Favorites"),
    PickerSymbol::new("moon.stars.fill", "Evenings"),
    PickerSymbol::new("person.fill", "Me"),
    PickerSymbol::new("person.2.fill", "Family"),
    PickerSymbol::new("building.2.fill", "Office"),
    PickerSymbol::new("terminal.fill", "Terminal"),
    PickerSymbol::new("server.rack", "Servers"),
    PickerSymbol::new("flask.fill", "Lab"),
    PickerSymbol::new("lightbulb.fill", "Ideas"),
    PickerSymbol::new("sparkles", "Side Projects"),
    PickerSymbol::new("newspaper.fill", "News"),
    PickerSymbol::new("film.fill", "Movies"),
    PickerSymbol::new("headphones", "Podcasts"),
    PickerSymbol::new("sportscourt.fill", "Sports"),
    PickerSymbol::new("bicycle", "Cycling"),
    PickerSymbol::new("fork.knife", "Food"),
    PickerSymbol::new("gift.fill", "Gifts"),
    PickerSymbol::new("stethoscope", "Health"),
    PickerSymbol::new("chart.line.uptrend.xyaxis", "Stocks"),
    PickerSymbol::new("envelope.fill", "Mail"),
    PickerSymbol::new("bubble.left.and.bubble.right.fill", "Chat"),
    PickerSymbol::new("calendar", "Calendar"),
    PickerSymbol::new("mountain.2.fill", "Outdoors"),
    PickerSymbol::new("beach.umbrella.fill", "Holiday"),
    PickerSymbol::new("lock.fill", "Private"),
    PickerSymbol::new("flame.fill", "Hot"),
    PickerSymbol::new("bolt.fill", "Energy"),
];
