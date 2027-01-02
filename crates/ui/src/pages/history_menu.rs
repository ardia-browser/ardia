use super::history_model::RowMenuItem;
use crate::host::NativeMenuItem;

pub const SEARCH_PAGE_TEXT: &str = "Search Text in This Page";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClearRange {
    Hour,
    Day,
    Week,
    Month,
    All,
}

impl ClearRange {
    pub const ALL: [ClearRange; 5] = [
        ClearRange::Hour,
        ClearRange::Day,
        ClearRange::Week,
        ClearRange::Month,
        ClearRange::All,
    ];

    pub fn title(self) -> &'static str {
        match self {
            ClearRange::Hour => "Last hour",
            ClearRange::Day => "Last 24 hours",
            ClearRange::Week => "Last 7 days",
            ClearRange::Month => "Last 4 weeks",
            ClearRange::All => "All time",
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            ClearRange::Hour => "hour",
            ClearRange::Day => "day",
            ClearRange::Week => "week",
            ClearRange::Month => "month",
            ClearRange::All => "all",
        }
    }

    pub fn span_ms(self) -> Option<i64> {
        match self {
            ClearRange::Hour => Some(3_600_000),
            ClearRange::Day => Some(86_400_000),
            ClearRange::Week => Some(7 * 86_400_000),
            ClearRange::Month => Some(28 * 86_400_000),
            ClearRange::All => None,
        }
    }
}

pub(super) fn native_row_menu(
    count: usize,
    page_text: bool,
    removable: bool,
) -> Vec<NativeMenuItem> {
    if count > 1 {
        return vec![
            NativeMenuItem::new("openAll", format!("Open {count} in New Tabs"), "plus.app"),
            NativeMenuItem::new(
                "openAllWindow",
                format!("Open {count} in New Window"),
                "macwindow.badge.plus",
            ),
            NativeMenuItem::new(
                "openAllIncognito",
                format!("Open {count} in Incognito Window"),
                "ardia.eyes",
            ),
            NativeMenuItem::separator(),
            NativeMenuItem::new("copy", format!("Copy {count} Links"), "link"),
            NativeMenuItem::new(
                "copyMarkdown",
                format!("Copy {count} Links as Markdown"),
                "link",
            )
            .alternate(),
            NativeMenuItem::separator(),
            NativeMenuItem::new(
                "remove",
                format!("Remove {count} Pages from History…"),
                "trash",
            ),
        ];
    }
    let text = NativeMenuItem::new("text", SEARCH_PAGE_TEXT, "text.magnifyingglass");
    let mut items = vec![
        NativeMenuItem::new("tab", "Open in New Tab", "plus.app"),
        NativeMenuItem::new("split", "Open in Split View", "rectangle.split.2x1"),
        NativeMenuItem::new("openIn", "Open in", "macwindow").children(vec![
            NativeMenuItem::new("window", "New Window", "macwindow.badge.plus"),
            NativeMenuItem::new("incognito", "Incognito Window", "ardia.eyes"),
        ]),
        NativeMenuItem::separator(),
        NativeMenuItem::new("copy", "Copy Link", "link"),
        NativeMenuItem::new("copyMarkdown", "Copy Link as Markdown", "link").alternate(),
        NativeMenuItem::new("more", "More from This Site", "magnifyingglass"),
    ];
    items.extend(page_text.then_some(text));
    if !removable {
        return items;
    }
    items.push(NativeMenuItem::separator());
    items.push(NativeMenuItem::new(
        "remove",
        "Remove from History",
        "trash",
    ));
    items
}

pub fn row_menu_choice(id: &str) -> Option<RowMenuItem> {
    Some(match id {
        "tab" => RowMenuItem::OpenInNewTab,
        "split" => RowMenuItem::OpenInSplitView,
        "window" => RowMenuItem::OpenInNewWindow,
        "incognito" => RowMenuItem::OpenInIncognitoWindow,
        "openAll" => RowMenuItem::OpenAllInNewTabs,
        "openAllWindow" => RowMenuItem::OpenAllInNewWindow,
        "openAllIncognito" => RowMenuItem::OpenAllInIncognitoWindow,
        "copy" => RowMenuItem::CopyLink,
        "copyMarkdown" => RowMenuItem::CopyLinkAsMarkdown,
        "more" => RowMenuItem::MoreFromThisSite,
        "text" => RowMenuItem::SearchPageText,
        "remove" => RowMenuItem::Remove,
        _ => return None,
    })
}
