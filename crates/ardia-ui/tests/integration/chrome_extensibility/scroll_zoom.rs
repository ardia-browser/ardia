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
