use super::*;

const ESCAPE_SHELL: &str = r##"
export default function Sheet(_props: any, cx: any) {
  const [open, setOpen] = cx.useState(true);
  const close = (event: any) => {
    console.log(JSON.stringify(event));
    setOpen(false);
  };
  return <div class="size-full" {...(open ? { onEscape: close } : {})} />;
}
"##;

#[gpui::test]
fn escape_reaches_a_focused_view_only_while_it_asks_for_it(cx: &mut TestAppContext) {
    let opened = Opened::open(cx, |_| {});
    let page = opened.drawn(cx, "page");
    let source = MemorySource::new();
    source.insert("sheet.tsx", ESCAPE_SHELL);
    let runtime =
        ShellRuntime::spawn(RuntimeConfig::memory(source).widgets(Arc::new(ardia_widgets())))
            .unwrap();
    let shell = cx.update(|cx| {
        cx.new(|cx| ShellView::manual(runtime.clone(), MountSpec::new("sheet.tsx"), cx))
    });
    let root = cx.update(|cx| {
        chrome_slots::register(
            view_contribution(
                "sheet",
                SlotId::ContentRoot,
                Composition::Replace,
                shell.clone().into(),
            ),
            cx,
        )
    });
    let settle = |cx: &mut TestAppContext| {
        cx.update(|cx| shell.update(cx, |view, cx| view.flush(SHELL_TIMEOUT, cx)));
        opened.settle(cx);
    };
    let heard = || {
        assert!(runtime.barrier(SHELL_TIMEOUT));
        runtime.diagnostics().console().len()
    };
    let passed_on = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = passed_on.clone();
    let watch = cx.update(|cx| {
        cx.observe_keystrokes(move |event, _, _| {
            if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
                count.set(count.get() + 1);
            }
        })
    });
    settle(cx);
    opened.visual(cx).simulate_keystrokes("escape");
    settle(cx);
    assert_eq!(heard(), 0, "a view without the keyboard doesn't take it");
    opened
        .visual(cx)
        .simulate_click(page.center(), Modifiers::none());
    settle(cx);
    opened.visual(cx).update(|window, cx| window.blur(cx));
    settle(cx);
    opened.visual(cx).simulate_keystrokes("escape");
    settle(cx);
    assert_eq!(heard(), 0, "a blurred view doesn't take the keyboard back");
    opened
        .visual(cx)
        .simulate_click(page.center(), Modifiers::none());
    settle(cx);
    opened.visual(cx).simulate_keystrokes("shift-escape");
    settle(cx);
    assert_eq!(heard(), 0);
    let before = passed_on.get();
    opened.visual(cx).simulate_keystrokes("escape");
    settle(cx);
    assert_eq!(heard(), 1);
    assert_eq!(
        passed_on.get(),
        before,
        "Ardia never sees one the view took"
    );
    opened.visual(cx).simulate_keystrokes("escape");
    settle(cx);
    assert_eq!(heard(), 1);
    assert_eq!(
        passed_on.get(),
        before + 1,
        "once it's closed, Escape is Ardia's again"
    );

    drop(watch);
    cx.update(|cx| assert!(root.dispose(cx)));
    opened.settle(cx);
    assert!(runtime.shutdown(SHELL_TIMEOUT));
}
