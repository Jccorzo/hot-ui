//! Keyed state set by an interpreted click handler survives reloads that land before the next
//! frame. Two watched files (`confirm_views/rows_a.rs`, `rows_b.rs`) read and toggle one keyed
//! `String` under the same key; `footer_c.rs` shares nothing with them.

#![cfg(all(feature = "capture", feature = "hot-ui"))]

#[path = "confirm_views/confirm_host.rs"]
mod confirm_host;
#[path = "confirm_views/footer_c.rs"]
mod footer_c;
#[path = "confirm_views/rows_a.rs"]
mod rows_a;
#[path = "confirm_views/rows_b.rs"]
mod rows_b;

use std::path::{Path, PathBuf};

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Context, IntoElement, Point, Render, TestAppContext,
    Window, WindowBounds, WindowOptions, px, size,
};
use hot_ui::HotRegistry;

static REGISTRY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct Host;

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        confirm_host::confirm_host(window, cx)
    }
}

fn view(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/confirm_views/{name}.rs"))
}

fn open(cx: &mut TestAppContext) -> AnyWindowHandle {
    cx.update(meridian_showcase::init);
    cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(600.), px(400.)),
            })),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| cx.new(|_| Host))
            .expect("window opens")
            .0
    })
}

fn frame(cx: &mut TestAppContext, window: AnyWindowHandle) {
    cx.run_until_parked();
    cx.update_window(window, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

fn shown(cx: &mut TestAppContext, window: AnyWindowHandle, id: &str) -> bool {
    cx.update_window(window, |_, window, _| {
        window.try_find(id.to_string()).is_some()
    })
    .unwrap()
}

fn click(cx: &mut TestAppContext, window: AnyWindowHandle, id: &str) {
    cx.update_window(window, |_, window, cx| window.click(id.to_string(), cx))
        .unwrap();
}

fn reload(name: &str) {
    HotRegistry::global()
        .reload_file(&view(name))
        .unwrap_or_else(|e| panic!("reloading {name}: {e}"));
}

/// The confirm bars on screen, in a fixed order.
fn bars(cx: &mut TestAppContext, window: AnyWindowHandle) -> Vec<&'static str> {
    ["a-alpha", "a-beta", "b-gamma", "b-delta"]
        .into_iter()
        .filter(|k| shown(cx, window, &format!("{k}-confirm")))
        .collect()
}

/// Renders compiled, reloads the three views and renders them interpreted.
fn interpreted(cx: &mut TestAppContext) -> AnyWindowHandle {
    let window = open(cx);
    frame(cx, window);
    for name in ["rows_a", "rows_b", "footer_c", "confirm_host"] {
        reload(name);
    }
    cx.update_window(window, |_, window, cx| {
        window.refresh();
        window.render_frame(cx);
    })
    .unwrap();
    window
}

fn no_diagnostics() {
    let all = hot_ui::all_diagnostics();
    assert!(all.is_empty(), "{all:?}");
}

/// Click, `between` before the next frame, then check the bars; twice, toggling from each file.
fn survives(cx: &mut TestAppContext, between: impl Fn()) -> AnyWindowHandle {
    let window = interpreted(cx);
    assert_eq!(bars(cx, window), Vec::<&str>::new());
    click(cx, window, "a-alpha-btn");
    between();
    frame(cx, window);
    assert_eq!(
        bars(cx, window),
        vec!["a-alpha"],
        "after the click from rows_a"
    );
    click(cx, window, "b-gamma-btn");
    between();
    frame(cx, window);
    assert_eq!(
        bars(cx, window),
        vec!["b-gamma"],
        "after the click from rows_b"
    );
    click(cx, window, "b-gamma-btn");
    between();
    frame(cx, window);
    assert_eq!(
        bars(cx, window),
        Vec::<&str>::new(),
        "after toggling it off"
    );
    no_diagnostics();
    window
}

fn locked() -> std::sync::MutexGuard<'static, ()> {
    let guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    HotRegistry::global().reset_for_test();
    guard
}

#[gpui_kit::test]
fn the_state_survives_a_reload_of_the_same_file_unchanged(cx: &mut TestAppContext) {
    let _guard = locked();
    survives(cx, || reload("rows_a"));
}

#[gpui_kit::test]
fn the_state_survives_a_reload_of_the_same_file_with_an_unrelated_edit(cx: &mut TestAppContext) {
    let _guard = locked();
    let source = std::fs::read_to_string(view("rows_a")).unwrap();
    let n = std::cell::Cell::new(0);
    let edited = |n: u32| {
        source.replace(
            ".child(key)",
            &format!(".child(key).child(div().id(format!(\"a-{{key}}-edit-{n}\")).test_support())"),
        )
    };
    let window = survives(cx, || {
        n.set(n.get() + 1);
        HotRegistry::reload_source_for_test(view("rows_a"), &edited(n.get()))
            .expect("edited rows_a");
    });
    // The frames ran the edited source.
    assert!(shown(cx, window, &format!("a-alpha-edit-{}", n.get())));
}

#[gpui_kit::test]
fn the_state_survives_a_reload_of_the_other_file_sharing_the_key(cx: &mut TestAppContext) {
    let _guard = locked();
    survives(cx, || reload("rows_b"));
}

#[gpui_kit::test]
fn the_state_survives_a_reload_of_an_unrelated_file(cx: &mut TestAppContext) {
    let _guard = locked();
    survives(cx, || reload("footer_c"));
}

/// The app under test on its own thread, while a sibling app on another thread reloads views
/// between each click and the next frame (`clicked` and `reloaded` force that order).
fn app_under_test(
    clicked: &std::sync::Barrier,
    reloaded: &std::sync::Barrier,
) -> Result<(), String> {
    let mut cx = TestAppContext::single();
    let cx = &mut cx;
    let window = interpreted(cx);
    // Every round passes both barriers, failed or not, so the sibling never waits forever.
    let mut failed = None;
    for (k, want) in [
        ("a-alpha", vec!["a-alpha"]),
        ("b-gamma", vec!["b-gamma"]),
        ("b-gamma", vec![]),
    ] {
        let button = format!("{k}-btn");
        if failed.is_none() {
            if shown(cx, window, &button) {
                click(cx, window, &button);
            } else {
                failed = Some(format!("`{button}` is not on screen before the click"));
            }
        }
        clicked.wait();
        reloaded.wait();
        if failed.is_none() {
            frame(cx, window);
            let seen = bars(cx, window);
            if seen != want {
                failed = Some(format!(
                    "after clicking {k} the frame shows {seen:?}, not {want:?}; diagnostics: {:?}",
                    hot_ui::all_diagnostics()
                ));
            }
        }
    }
    failed.map_or(Ok(()), Err)
}

/// The sibling app: renders its own window and, while the other app waits between a click and
/// its next frame, reloads a view that defines `rows` (so the last file loaded changes).
fn sibling_app(clicked: &std::sync::Barrier, reloaded: &std::sync::Barrier) {
    let mut cx = TestAppContext::single();
    let cx = &mut cx;
    let window = open(cx);
    frame(cx, window);
    for name in ["rows_a", "rows_b", "rows_a"] {
        clicked.wait();
        reload(name);
        frame(cx, window);
        reloaded.wait();
    }
}

#[test]
fn the_state_survives_a_reload_from_another_thread_between_a_click_and_the_next_frame() {
    let _guard = locked();
    let clicked = std::sync::Arc::new(std::sync::Barrier::new(2));
    let reloaded = std::sync::Arc::new(std::sync::Barrier::new(2));
    let sibling = {
        let (clicked, reloaded) = (clicked.clone(), reloaded.clone());
        std::thread::spawn(move || sibling_app(&clicked, &reloaded))
    };
    let tested = std::thread::spawn(move || app_under_test(&clicked, &reloaded));
    let result = tested.join().unwrap();
    sibling.join().unwrap();
    result.unwrap();
    no_diagnostics();
}
