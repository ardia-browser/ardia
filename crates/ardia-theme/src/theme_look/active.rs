use super::*;

pub fn space_defaults() -> Option<SpaceDefaults> {
    with_look(|look| look.and_then(|l| l.space_defaults))
}

pub fn space_presets() -> Option<Vec<SpacePreset>> {
    with_look(|look| {
        look.map(|l| l.space_presets.clone())
            .filter(|presets| !presets.is_empty())
    })
}

#[derive(Default)]
struct Looks {
    base: Option<ThemeLook>,
    plugin: crate::plugin_style::Style,
    effective: Option<ThemeLook>,
}

impl Looks {
    fn publish(&mut self) {
        self.effective = self.plugin.apply(self.base.as_ref());
        let look = self.effective.as_ref();
        publish_radii(look);
        publish_sizes(look);
        publish_optional(&PAGE_CARD_RADIUS, look.and_then(|l| l.page_card_radius));
        publish_optional(&WINDOW_CONTROLS_X, look.and_then(|l| l.window_controls_x));
        publish_tuned(look);
    }
}

static ACTIVE: std::sync::LazyLock<RwLock<Looks>> = std::sync::LazyLock::new(Default::default);

pub(crate) fn set_plugin_style(style: crate::plugin_style::Style) {
    let mut active = ACTIVE.write().unwrap_or_else(|p| p.into_inner());
    if active.plugin != style {
        style.publish_scales();
        active.plugin = style;
        active.publish();
    }
}

pub fn configured_width() -> Option<f32> {
    crate::dev_tokens::value(crate::dev_tokens::TokenSlot::MetricsSidebarWidth).or_else(|| {
        ACTIVE
            .read()
            .unwrap_or_else(|p| p.into_inner())
            .base
            .as_ref()?
            .sidebar_width
    })
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum ThreadLook {
    #[default]
    Inherit,
    Clear,
    Override(Box<ThemeLook>),
}

impl ThreadLook {
    pub fn from_override(look: Option<ThemeLook>) -> Self {
        match look {
            Some(look) => Self::Override(Box::new(look)),
            None => Self::Clear,
        }
    }
}

thread_local! {
    static THREAD_LOOK: std::cell::RefCell<ThreadLook> =
        const { std::cell::RefCell::new(ThreadLook::Inherit) };
}

pub fn set_thread_look(look: ThreadLook) {
    THREAD_LOOK.with(|cell| *cell.borrow_mut() = look);
}

pub(super) fn with_look<R>(read: impl FnOnce(Option<&ThemeLook>) -> R) -> R {
    THREAD_LOOK.with(|cell| match &*cell.borrow() {
        ThreadLook::Override(look) => read(Some(look)),
        ThreadLook::Clear => read(None),
        ThreadLook::Inherit => read(
            ACTIVE
                .read()
                .unwrap_or_else(|p| p.into_inner())
                .effective
                .as_ref(),
        ),
    })
}
static RADII_SET: [AtomicU32; 7] = [const { AtomicU32::new(UNTHEMED) }; 7];
static SIZES_SET: [AtomicU32; 7] = [const { AtomicU32::new(UNTHEMED) }; 7];

fn publish_sizes(look: Option<&ThemeLook>) {
    for (index, (_, size)) in TYPE_SIZES.iter().enumerate() {
        let themed = look
            .map(|l| l.sizes[index])
            .filter(|v| (v - size.base_points()).abs() > f32::EPSILON);
        SIZES_SET[index].store(themed.map_or(UNTHEMED, f32::to_bits), Ordering::Relaxed);
    }
}

pub fn themed_points(size: TypeSize) -> Option<f32> {
    let index = TYPE_SIZES.iter().position(|(_, s)| *s == size)?;
    let bits = SIZES_SET[index].load(Ordering::Relaxed);
    (bits != UNTHEMED).then(|| f32::from_bits(bits))
}

pub fn ui_family() -> Option<String> {
    with_look(|look| look?.family.clone())
}

pub fn mono_family() -> String {
    with_look(|look| look.map_or_else(|| MONO_FAMILY.to_owned(), |l| l.mono.clone()))
}
const UNTHEMED: u32 = u32::MAX;

fn publish_radii(look: Option<&ThemeLook>) {
    for (index, (name, base, _)) in RADII.iter().enumerate() {
        let themed = look
            .and_then(|l| l.radii.get(*name).copied())
            .filter(|v| (v - base).abs() > f32::EPSILON);
        RADII_SET[index].store(themed.map_or(UNTHEMED, f32::to_bits), Ordering::Relaxed);
    }
}

pub fn themed_radius(name: &str) -> Option<f32> {
    if let Some(radius) = crate::plugin_overlay::radius(name) {
        return Some(radius);
    }
    let index = RADII.iter().position(|(n, _, _)| *n == name)?;
    let bits = RADII_SET[index].load(Ordering::Relaxed);
    (bits != UNTHEMED).then(|| f32::from_bits(bits))
}

static PAGE_CARD_RADIUS: AtomicU32 = AtomicU32::new(UNTHEMED);
static WINDOW_CONTROLS_X: AtomicU32 = AtomicU32::new(UNTHEMED);

fn publish_optional(at: &AtomicU32, value: Option<f32>) {
    at.store(value.map_or(UNTHEMED, f32::to_bits), Ordering::Relaxed);
}

fn published(at: &AtomicU32) -> Option<f32> {
    let bits = at.load(Ordering::Relaxed);
    (bits != UNTHEMED).then(|| f32::from_bits(bits))
}

fn thread_or_published(
    read: impl FnOnce(&ThemeLook) -> Option<f32>,
    at: &AtomicU32,
) -> Option<f32> {
    THREAD_LOOK.with(|cell| match &*cell.borrow() {
        ThreadLook::Override(look) => read(look),
        ThreadLook::Clear => None,
        ThreadLook::Inherit => published(at),
    })
}

pub fn page_card_radius() -> Option<f32> {
    thread_or_published(|look| look.page_card_radius, &PAGE_CARD_RADIUS)
}

pub fn window_controls_x() -> Option<f32> {
    thread_or_published(|look| look.window_controls_x, &WINDOW_CONTROLS_X)
}

static TUNED: [AtomicU32; METRIC_COUNT] = [const { AtomicU32::new(UNTHEMED) }; METRIC_COUNT];
static LAYOUT_OPTIONS: AtomicU32 = AtomicU32::new(LayoutOptions::default_packed());

fn publish_tuned(look: Option<&ThemeLook>) {
    for (index, at) in TUNED.iter().enumerate() {
        publish_optional(at, look.and_then(|l| l.tuned[index]));
    }
    LAYOUT_OPTIONS.store(
        look.map_or_else(LayoutOptions::default, |l| l.layout)
            .packed(),
        Ordering::Relaxed,
    );
}

pub fn metric(metric: Metric) -> Option<f32> {
    let index = metric as usize;
    thread_or_published(|look| look.tuned[index], &TUNED[index])
}

pub fn layout_options() -> LayoutOptions {
    THREAD_LOOK.with(|cell| match &*cell.borrow() {
        ThreadLook::Override(look) => look.layout,
        ThreadLook::Clear => LayoutOptions::default(),
        ThreadLook::Inherit => LayoutOptions::unpacked(LAYOUT_OPTIONS.load(Ordering::Relaxed)),
    })
}

pub fn radius_limits() -> impl Iterator<Item = (&'static str, f32)> {
    RADII.iter().map(|(name, _, max)| (*name, *max))
}

pub fn set_active_look(look: Option<ThemeLook>) -> bool {
    let look = look.filter(|l| *l != ThemeLook::default());
    let mut active = ACTIVE.write().unwrap_or_else(|p| p.into_inner());
    if active.base == look {
        return false;
    }
    active.base = look;
    active.publish();
    crate::theme_file::bump_revision();
    true
}

pub fn active_look() -> Option<ThemeLook> {
    with_look(|look| look.cloned())
}

pub fn hides(part: &str) -> bool {
    with_look(|look| look.is_some_and(|l| l.hidden.iter().any(|h| h == part)))
}

pub fn address_field_bottom() -> bool {
    with_look(|look| look.is_some_and(|l| l.address_field_bottom))
}

pub fn new_tab_at_top() -> Option<bool> {
    with_look(|look| look?.new_tab.as_ref().map(|place| place == "top"))
}

pub fn themed_metrics() -> Option<LookMetrics> {
    crate::dev_tokens::metrics_over(with_look(|look| look.map(|l| l.metrics)))
}

pub fn home_sidebar_width() -> f32 {
    crate::dev_tokens::value(crate::dev_tokens::TokenSlot::MetricsSidebarWidth)
        .or_else(|| with_look(|look| look?.sidebar_width))
        .map_or(crate::layout::DEFAULT_SIDEBAR_WIDTH, f32::round)
}
