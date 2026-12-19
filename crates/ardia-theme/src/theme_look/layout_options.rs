pub(super) trait Choice: Copy + 'static {
    const NAMES: [(&'static str, Self); 2];
}

macro_rules! choice {
    ($name:ident { $off:ident = $off_key:literal, $on:ident = $on_key:literal }) => {
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
        pub enum $name {
            #[default]
            $off,
            $on,
        }

        impl $name {
            const fn packed_at(self, shift: u32) -> u32 {
                (matches!(self, Self::$on) as u32) << shift
            }

            const fn unpacked_at(bits: u32, shift: u32) -> Self {
                if bits & (1 << shift) != 0 {
                    Self::$on
                } else {
                    Self::$off
                }
            }
        }

        impl Choice for $name {
            const NAMES: [(&'static str, Self); 2] = [($off_key, Self::$off), ($on_key, Self::$on)];
        }
    };
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ProfileSwitcher {
    #[default]
    Automatic,
    Dots,
    Icons,
}

choice!(ProfileTitle { Header = "header", List = "list" });
choice!(ScrollBar { Shown = "shown", Hidden = "hidden" });
choice!(FieldControls { Hover = "hover", Always = "always" });
choice!(TabCloseButton { Hover = "hover", Selected = "selected" });
choice!(NavGlyph { Chevron = "chevron", Arrow = "arrow" });
choice!(PinnedRows { Fill = "fill", Balanced = "balanced" });
choice!(CommandBarHint { Row = "row", Field = "field" });
choice!(OpenTabLabel { Action = "action", Host = "host" });
choice!(ControlCursor { Pointer = "pointer", Arrow = "arrow" });
choice!(FieldHost { Strong = "strong", Quiet = "quiet" });
choice!(SpaceDivider { Dashed = "dashed", Solid = "solid" });
choice!(SpaceIcon { Muted = "muted", Vivid = "vivid" });
choice!(DarkChrome { Dark = "dark", Tinted = "tinted" });
choice!(PaletteSource { Stock = "stock", Derived = "derived" });
choice!(WindowMaterial { Hud = "hud", Vibrant = "vibrant" });
choice!(SpaceTint { Stock = "stock", Full = "full" });
choice!(TabTooltip { Address = "address", Rename = "rename" });
choice!(ToolbarSwipe { Off = "none", Spaces = "spaces" });

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LayoutOptions {
    pub profile_switcher: ProfileSwitcher,
    pub footer_new_button: bool,
    pub profile_title: ProfileTitle,
    pub scroll_bar: ScrollBar,
    pub field_controls: FieldControls,
    pub tab_close_button: TabCloseButton,
    pub search_glyph: bool,
    pub nav_glyph: NavGlyph,
    pub pinned_rows: PinnedRows,
    pub command_bar_hint: CommandBarHint,
    pub open_tab_label: OpenTabLabel,
    pub cursor: ControlCursor,
    pub field_host: FieldHost,
    pub space_divider: SpaceDivider,
    pub space_icon: SpaceIcon,
    pub dark_chrome: DarkChrome,
    pub space_palette: PaletteSource,
    pub window_material: WindowMaterial,
    pub space_tint: SpaceTint,
    pub tab_tooltip: TabTooltip,
    pub migration_banner: bool,
    pub toolbar_swipe: ToolbarSwipe,
}

impl Default for LayoutOptions {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl LayoutOptions {
    const DEFAULT: LayoutOptions = LayoutOptions {
        profile_switcher: ProfileSwitcher::Automatic,
        footer_new_button: false,
        profile_title: ProfileTitle::Header,
        scroll_bar: ScrollBar::Shown,
        field_controls: FieldControls::Hover,
        tab_close_button: TabCloseButton::Hover,
        search_glyph: false,
        nav_glyph: NavGlyph::Chevron,
        pinned_rows: PinnedRows::Fill,
        command_bar_hint: CommandBarHint::Row,
        open_tab_label: OpenTabLabel::Action,
        cursor: ControlCursor::Pointer,
        field_host: FieldHost::Strong,
        space_divider: SpaceDivider::Dashed,
        space_icon: SpaceIcon::Muted,
        dark_chrome: DarkChrome::Dark,
        space_palette: PaletteSource::Stock,
        window_material: WindowMaterial::Hud,
        space_tint: SpaceTint::Stock,
        tab_tooltip: TabTooltip::Address,
        migration_banner: false,
        toolbar_swipe: ToolbarSwipe::Off,
    };

    pub(super) const fn default_packed() -> u32 {
        Self::DEFAULT.packed()
    }

    pub(super) const fn packed(self) -> u32 {
        let switcher = match self.profile_switcher {
            ProfileSwitcher::Automatic => 0,
            ProfileSwitcher::Dots => 1,
            ProfileSwitcher::Icons => 2,
        };
        switcher
            | (self.footer_new_button as u32) << 2
            | self.profile_title.packed_at(3)
            | self.scroll_bar.packed_at(4)
            | self.field_controls.packed_at(5)
            | self.tab_close_button.packed_at(6)
            | (self.search_glyph as u32) << 7
            | self.nav_glyph.packed_at(8)
            | self.pinned_rows.packed_at(9)
            | self.command_bar_hint.packed_at(10)
            | self.open_tab_label.packed_at(11)
            | self.cursor.packed_at(12)
            | self.field_host.packed_at(13)
            | self.space_divider.packed_at(14)
            | self.space_icon.packed_at(15)
            | self.dark_chrome.packed_at(16)
            | self.space_palette.packed_at(17)
            | self.window_material.packed_at(18)
            | self.space_tint.packed_at(19)
            | self.tab_tooltip.packed_at(20)
            | (self.migration_banner as u32) << 21
            | self.toolbar_swipe.packed_at(22)
    }

    pub(super) const fn unpacked(bits: u32) -> Self {
        LayoutOptions {
            profile_switcher: match bits & 0b11 {
                1 => ProfileSwitcher::Dots,
                2 => ProfileSwitcher::Icons,
                _ => ProfileSwitcher::Automatic,
            },
            footer_new_button: bits & (1 << 2) != 0,
            profile_title: ProfileTitle::unpacked_at(bits, 3),
            scroll_bar: ScrollBar::unpacked_at(bits, 4),
            field_controls: FieldControls::unpacked_at(bits, 5),
            tab_close_button: TabCloseButton::unpacked_at(bits, 6),
            search_glyph: bits & (1 << 7) != 0,
            nav_glyph: NavGlyph::unpacked_at(bits, 8),
            pinned_rows: PinnedRows::unpacked_at(bits, 9),
            command_bar_hint: CommandBarHint::unpacked_at(bits, 10),
            open_tab_label: OpenTabLabel::unpacked_at(bits, 11),
            cursor: ControlCursor::unpacked_at(bits, 12),
            field_host: FieldHost::unpacked_at(bits, 13),
            space_divider: SpaceDivider::unpacked_at(bits, 14),
            space_icon: SpaceIcon::unpacked_at(bits, 15),
            dark_chrome: DarkChrome::unpacked_at(bits, 16),
            space_palette: PaletteSource::unpacked_at(bits, 17),
            window_material: WindowMaterial::unpacked_at(bits, 18),
            space_tint: SpaceTint::unpacked_at(bits, 19),
            tab_tooltip: TabTooltip::unpacked_at(bits, 20),
            migration_banner: bits & (1 << 21) != 0,
            toolbar_swipe: ToolbarSwipe::unpacked_at(bits, 22),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layout_options_survive_packing() {
        for switcher in [
            ProfileSwitcher::Automatic,
            ProfileSwitcher::Dots,
            ProfileSwitcher::Icons,
        ] {
            for bits in 0..2097152u32 {
                let options = LayoutOptions {
                    profile_switcher: switcher,
                    footer_new_button: bits & 1 != 0,
                    profile_title: ProfileTitle::unpacked_at(bits, 1),
                    scroll_bar: ScrollBar::unpacked_at(bits, 2),
                    field_controls: FieldControls::unpacked_at(bits, 3),
                    tab_close_button: TabCloseButton::unpacked_at(bits, 4),
                    search_glyph: bits & 32 != 0,
                    nav_glyph: NavGlyph::unpacked_at(bits, 6),
                    pinned_rows: PinnedRows::unpacked_at(bits, 7),
                    command_bar_hint: CommandBarHint::unpacked_at(bits, 8),
                    open_tab_label: OpenTabLabel::unpacked_at(bits, 9),
                    cursor: ControlCursor::unpacked_at(bits, 10),
                    field_host: FieldHost::unpacked_at(bits, 11),
                    space_divider: SpaceDivider::unpacked_at(bits, 12),
                    space_icon: SpaceIcon::unpacked_at(bits, 13),
                    dark_chrome: DarkChrome::unpacked_at(bits, 14),
                    space_palette: PaletteSource::unpacked_at(bits, 15),
                    window_material: WindowMaterial::unpacked_at(bits, 16),
                    space_tint: SpaceTint::unpacked_at(bits, 17),
                    tab_tooltip: TabTooltip::unpacked_at(bits, 18),
                    migration_banner: bits & 524288 != 0,
                    toolbar_swipe: ToolbarSwipe::unpacked_at(bits, 20),
                };
                assert_eq!(LayoutOptions::unpacked(options.packed()), options);
            }
        }
        assert_eq!(
            LayoutOptions::unpacked(LayoutOptions::default_packed()),
            LayoutOptions::default()
        );
    }

    #[test]
    fn every_default_choice_packs_to_zero() {
        assert_eq!(LayoutOptions::default_packed(), 0);
    }
}
