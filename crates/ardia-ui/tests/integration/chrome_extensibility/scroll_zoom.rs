use super::*;

const ZOOM_SHELL: &str = r##"
import { ScrollView } from "ardia/widgets";
export default function Pages(_props: any, cx: any) {
  const [answer, setAnswer] = cx.useState({ gesture: 0, scale: 1 });
  const heard = (event: any) => {
    console.log(JSON.stringify(event));
    setAnswer({ gesture: event.gesture, scale: event.scale });
  };
  return (
    <ScrollView direction="both" zoomGesture={answer.gesture} zoomScale={answer.scale} zoomMin={0.5} zoomMax={2} onZoom={heard}>
      <div class="w-[3000px] h-[4000px]" />
    </ScrollView>
  );
}
"##;

#[gpui::test]
fn a_pinch_reports_one_running_scale_within_the_views_limits(cx: &mut TestAppContext) {
    let opened = Opened::open(cx, |_| {});
    let source = MemorySource::new();
    source.insert("pages.tsx", ZOOM_SHELL);
    let runtime =
        ShellRuntime::spawn(RuntimeConfig::memory(source).widgets(Arc::new(ardia_widgets())))
            .unwrap();
    let shell = cx.update(|cx| {
        cx.new(|cx| ShellView::manual(runtime.clone(), MountSpec::new("pages.tsx"), cx))
    });
    let root = cx.update(|cx| {
        chrome_slots::register(
            view_contribution(
                "pages",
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
    let viewport = opened.drawn(cx, "shell-scroll-view");
    let position = viewport.origin + point(px(60.0), px(70.0));
    let pinch = |cx: &mut TestAppContext, delta: f32, phase: gpui::TouchPhase| {
        opened.visual(cx).simulate_event(gpui::PinchEvent {
            position,
            delta,
            phase,
            ..Default::default()
        });
        settle(cx);
        assert!(runtime.barrier(SHELL_TIMEOUT));
        let line = runtime
            .diagnostics()
            .console()
            .pop()
            .expect("a zoom was reported");
        serde_json::from_str::<serde_json::Value>(&line.message).unwrap()
    };
    let started = pinch(cx, 0.25, gpui::TouchPhase::Started);
    assert_eq!(started["gesture"], 1);
    assert_eq!(started["phase"], "started");
    assert_eq!(started["localX"], 60.0);
    assert_eq!(started["localY"], 70.0);
    assert!((started["scale"].as_f64().unwrap() - 0.25_f64.exp()).abs() < 1e-4);
    let moved = pinch(cx, 0.25, gpui::TouchPhase::Moved);
    assert!((moved["scale"].as_f64().unwrap() - 0.5_f64.exp()).abs() < 1e-4);
    let capped = pinch(cx, 0.5, gpui::TouchPhase::Moved);
    assert_eq!(capped["scale"], 2.0);
    let ended = pinch(cx, 0.0, gpui::TouchPhase::Ended);
    assert_eq!(
        (&ended["gesture"], &ended["phase"]),
        (&1.into(), &"ended".into())
    );
    let again = pinch(cx, -0.25, gpui::TouchPhase::Started);
    assert_eq!(again["gesture"], 2);
    assert!((again["scale"].as_f64().unwrap() - (-0.25_f64).exp()).abs() < 1e-4);

    cx.update(|cx| assert!(root.dispose(cx)));
    opened.settle(cx);
    assert!(runtime.shutdown(SHELL_TIMEOUT));
}

const OVERLAY_SHELL: &str = r##"
import { LiquidGlass, ScrollView } from "ardia/widgets";
const seen = (name: string) => (event: any) => console.log(`${name} ${event.scrollTop}`);
export default function Pages() {
  return (
    <div class="relative size-full" onScroll={() => console.log("heard 1")}>
      <ScrollView direction="both" class="size-full" onViewport={seen("page")}>
        <div class="w-[200px] h-[4000px]" />
      </ScrollView>
      <LiquidGlass class="absolute left-0 top-0 w-[200px] h-[200px] flex flex-col overscroll-contain">
        <div class="h-[100px] shrink-0" />
        <ScrollView direction="vertical" class="h-[100px]" onViewport={seen("list")}>
          <div class="h-[160px]" />
        </ScrollView>
      </LiquidGlass>
      <div class="absolute left-0 top-[200px] w-[200px] h-[100px]">
        <ScrollView direction="vertical" class="size-full" onViewport={seen("bare")}>
          <div class="h-[160px]" />
        </ScrollView>
      </div>
      <div class="absolute left-0 top-[300px] w-[200px] h-[60px] overscroll-contain" />
      <LiquidGlass class="absolute left-0 top-[500px] w-[200px] h-[60px] overscroll-contain" />
    </div>
  );
}
"##;

#[gpui::test]
fn the_wheel_over_a_panel_or_a_list_never_moves_the_page_behind_it(cx: &mut TestAppContext) {
    let opened = Opened::open(cx, |_| {});
    let origin = opened.drawn(cx, "page").origin;
    let source = MemorySource::new();
    source.insert("pages.tsx", OVERLAY_SHELL);
    let runtime =
        ShellRuntime::spawn(RuntimeConfig::memory(source).widgets(Arc::new(ardia_widgets())))
            .unwrap();
    let shell = cx.update(|cx| {
        cx.new(|cx| ShellView::manual(runtime.clone(), MountSpec::new("pages.tsx"), cx))
    });
    let root = cx.update(|cx| {
        chrome_slots::register(
            view_contribution(
                "pages",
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
    let top_of = |name: &str| {
        assert!(runtime.barrier(SHELL_TIMEOUT));
        runtime
            .diagnostics()
            .console()
            .iter()
            .rev()
            .find_map(|line| line.message.strip_prefix(name)?.trim().parse::<f64>().ok())
            .unwrap_or(0.0)
    };
    let wheel = |cx: &mut TestAppContext, y: f32| {
        for _ in 0..12 {
            opened.visual(cx).simulate_event(gpui::ScrollEvent {
                position: origin + point(px(60.0), px(y)),
                delta: gpui::ScrollDelta::Pixels(point(px(1.0), px(-12.0))),
                ..Default::default()
            });
            settle(cx);
        }
    };
    for (name, y) in [("list", 150.0), ("bare", 250.0)] {
        wheel(cx, y);
        assert_eq!(top_of(name), 60.0, "{name} scrolls to its end");
        assert_eq!(top_of("page"), 0.0, "the page moved under {name}");
    }
    assert_eq!(
        top_of("heard"),
        1.0,
        "a view still hears the wheel over its lists"
    );
    for y in [50.0, 330.0, 530.0] {
        wheel(cx, y);
        assert_eq!(top_of("page"), 0.0, "the page moved under a surface at {y}");
    }
    wheel(cx, 420.0);
    assert_eq!(top_of("page"), 144.0, "the page itself still scrolls");

    cx.update(|cx| assert!(root.dispose(cx)));
    opened.settle(cx);
    assert!(runtime.shutdown(SHELL_TIMEOUT));
}
