use super::*;

const READER_SHELL: &str = r##"
import { SelectableText } from "ardia/widgets";
export default function Reader(_props: any, cx: any) {
  const [nonces, setNonces] = cx.useState({ select: 0, clear: 0 });
  const [first, setFirst] = cx.useState("First words here");
  const heard = (event: any) => console.log(JSON.stringify(event));
  const leaf = (order: number, text: string) => (
    <SelectableText key={`leaf-${order}`} class="w-[300px] text-[16px] text-foreground" group="read" order={order} text={text} marks={[{ start: 0, end: 3, color: "#ffd400" }]} selectNonce={nonces.select} clearNonce={nonces.clear} onSelection={heard} />
  );
  return (
    <div class="flex flex-col size-full" onKeyDown={(event: any) => event.key === "t" ? setFirst("é") : setNonces((now: any) => (event.key === "a" ? { ...now, select: now.select + 1 } : { ...now, clear: now.clear + 1 }))}>
      {leaf(0, first)}
      {leaf(1, "Second line of words")}
      {leaf(2, "Third")}
    </div>
  );
}
"##;

#[gpui::test]
fn text_selects_across_widgets_by_word_and_as_a_whole(cx: &mut TestAppContext) {
    let opened = Opened::open(cx, |_| {});
    let source = MemorySource::new();
    source.insert("reader.tsx", READER_SHELL);
    let runtime =
        ShellRuntime::spawn(RuntimeConfig::memory(source).widgets(Arc::new(ardia_widgets())))
            .unwrap();
    let shell = cx.update(|cx| {
        cx.new(|cx| ShellView::manual(runtime.clone(), MountSpec::new("reader.tsx"), cx))
    });
    let root = cx.update(|cx| {
        chrome_slots::register(
            view_contribution(
                "reader",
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
    settle(cx);
    let last = || {
        assert!(runtime.barrier(SHELL_TIMEOUT));
        let line = runtime
            .diagnostics()
            .console()
            .pop()
            .expect("a selection was reported");
        serde_json::from_str::<serde_json::Value>(&line.message).unwrap()
    };
    let bottom_leaf = opened.drawn(cx, "shell-selectable-text");
    let line = bottom_leaf.size.height;
    let first = bottom_leaf.origin - point(px(0.0), line * 2.0);
    let start = first + point(px(1.0), line / 2.0);
    let end = first + point(px(290.0), line * 1.5);
    let none = Modifiers::none();

    let mut visual = opened.visual(cx);
    visual.simulate_mouse_down(start, gpui::MouseButton::Left, none);
    settle(cx);
    let pressed = last();
    assert_eq!(pressed["pressed"], true);
    assert_eq!(pressed["text"], "");
    let mut visual = opened.visual(cx);
    visual.simulate_mouse_move(end, gpui::MouseButton::Left, none);
    visual.simulate_mouse_up(end, gpui::MouseButton::Left, none);
    settle(cx);
    let dragged = last();
    assert_eq!(dragged["pressed"], false);
    assert_eq!(dragged["text"], "First words here\n\nSecond line of words");
    assert_eq!(dragged["parts"][1]["order"], 1);
    assert_eq!(dragged["parts"][1]["end"], 20);
    assert_eq!(dragged["y"], 0.0);

    let mut visual = opened.visual(cx);
    for click_count in [1, 2] {
        visual.simulate_event(gpui::MouseDownEvent {
            position: start,
            modifiers: none,
            button: gpui::MouseButton::Left,
            click_count,
            first_mouse: false,
        });
        visual.simulate_event(gpui::MouseUpEvent {
            position: start,
            modifiers: none,
            button: gpui::MouseButton::Left,
            click_count,
        });
    }
    settle(cx);
    assert_eq!(last()["text"], "First", "a double click takes the word");

    opened.visual(cx).simulate_keystrokes("t");
    settle(cx);
    settle(cx);
    assert_eq!(
        last()["text"],
        "",
        "new text drops a selection made in the old"
    );

    opened.visual(cx).simulate_keystrokes("a");
    settle(cx);
    settle(cx);
    assert_eq!(last()["text"], "é\n\nSecond line of words\n\nThird");
    opened.visual(cx).simulate_keystrokes("x");
    settle(cx);
    settle(cx);
    assert_eq!(last()["parts"].as_array().map(Vec::len), Some(0));

    cx.update(|cx| assert!(root.dispose(cx)));
    opened.settle(cx);
    assert!(runtime.shutdown(SHELL_TIMEOUT));
}
