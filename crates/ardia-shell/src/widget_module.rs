use std::fmt::Write as _;

use crate::engine::WidgetExport;
use crate::host_module::json_string;
use crate::widgets::NativeWidgetRegistry;

pub(crate) fn widget_exports(widgets: &NativeWidgetRegistry) -> Vec<WidgetExport> {
    widgets
        .iter()
        .map(|(name, widget)| WidgetExport {
            name: name.to_owned(),
            accepts_children: widget.accepts_children(),
            events: widget
                .events()
                .iter()
                .map(|(event, _)| (*event).to_owned())
                .collect(),
        })
        .collect()
}

pub(crate) fn widgets_module_source(widgets: &[WidgetExport]) -> String {
    let mut source = String::from("const __ui = globalThis.__ardiaUi;\n");
    for widget in widgets {
        let name = &widget.name;
        let _ = writeln!(
            source,
            "export const {name} = (props) => __ui.widget({}, props);",
            json_string(name)
        );
        let _ = writeln!(
            source,
            "{name}.acceptsChildren = {};\n{name}.events = globalThis.Object.freeze([{}]);",
            widget.accepts_children,
            widget
                .events
                .iter()
                .map(|event| json_string(event))
                .collect::<Vec<_>>()
                .join(", ")
        );
    }
    source
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widgets_tell_plugins_what_they_hold_and_report() {
        let source = widgets_module_source(&[
            WidgetExport {
                name: "ScrollView".to_owned(),
                accepts_children: true,
                events: vec!["viewport".to_owned(), "fileDrop".to_owned()],
            },
            WidgetExport {
                name: "Icon".to_owned(),
                accepts_children: false,
                events: Vec::new(),
            },
        ]);
        assert!(source.contains("ScrollView.acceptsChildren = true;"));
        assert!(source.contains(
            "ScrollView.events = globalThis.Object.freeze([\"viewport\", \"fileDrop\"]);"
        ));
        assert!(source.contains("Icon.acceptsChildren = false;"));
        assert!(source.contains("Icon.events = globalThis.Object.freeze([]);"));
    }
}
