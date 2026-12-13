//! Headless checks for the uplink control deck: every `gpui-kit` widget on it builds, and
//! clicking the switch, radios, toggles, groups and tabs hands the typed payload (`&bool`,
//! `&usize`, `&Vec<usize>`, `&Vec<bool>`) to the action, compiled and (with `hot-ui`)
//! interpreted.

#![cfg(feature = "capture")]

use gpui_kit::component::WindowExt as _;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, IntoElement,
    ParentElement as _, Point, Render, Styled as _, TestAppContext, Window, WindowBounds,
    WindowOptions, div, px, size,
};
use meridian_showcase::hot_bridge::UiCallback;
use meridian_showcase::init;
use meridian_showcase::model::{ControlDeckAction, ControlDeckProps};
use meridian_showcase::ui::control_deck::render_control_deck;

#[cfg(feature = "hot-ui")]
static REGISTRY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

struct DeckHarness {
    props: ControlDeckProps,
    log: Vec<ControlDeckAction>,
}

impl Render for DeckHarness {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let weak = cx.weak_entity();
        let on_action =
            UiCallback::new(move |a: ControlDeckAction, _w: &mut Window, cx: &mut App| {
                let _ = weak.update(cx, |this, cx| {
                    this.props.apply(&a);
                    this.log.push(a);
                    cx.notify();
                });
            });
        div()
            .size_full()
            .p_4()
            .child(render_control_deck(&self.props, on_action, window, cx))
    }
}

fn open_deck(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<DeckHarness>) {
    cx.executor().allow_parking();
    cx.update(init);
    cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1100.), px(700.)),
            })),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| {
            cx.new(|_| DeckHarness {
                props: ControlDeckProps::default(),
                log: Vec::new(),
            })
        })
        .expect("deck window opens")
    })
}

/// Clicks every interactive control and checks what reached the action.
fn exercise(cx: &mut TestAppContext, window: AnyWindowHandle, deck: &Entity<DeckHarness>) {
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        for id in [
            "meridian-control-deck",
            "deck-operator",
            "deck-arm",
            "deck-polar",
            "deck-lock",
            "deck-details",
            "deck-telemetry",
        ] {
            assert!(window.try_find(id).is_some(), "missing {id}");
        }

        window.click("deck-arm", cx);
        window.click("deck-polar", cx);
        window.click("deck-lock", cx);
        window.click(("deck-antenna", 2usize), cx);
        window.click(("deck-channel", 1usize), cx);
        window.click(("deck-band", 2usize), cx);
        window.click(("deck-tab", 1usize), cx);
        window.render_frame(cx);
        assert_eq!(
            deck.read(cx).log,
            vec![
                ControlDeckAction::ArmUplink(true),
                ControlDeckAction::SetCircular(true),
                ControlDeckAction::LockCarrier(true),
                ControlDeckAction::SelectAntenna(2),
                ControlDeckAction::SetChannels(vec![true, true, false]),
                ControlDeckAction::SetBands(vec![0, 2]),
                ControlDeckAction::SelectTab(1),
            ]
        );
        // The state moved, and the next click starts from it.
        window.click("deck-arm", cx);
        window.render_frame(cx);
        assert_eq!(
            deck.read(cx).log.last(),
            Some(&ControlDeckAction::ArmUplink(false))
        );

        // Notification.
        window.click("deck-save", cx);
        window.render_frame(cx);
        assert_eq!(window.notifications(cx).len(), 1);

        // Alert dialog: open, then confirm with Enter.
        window.click("deck-arm", cx);
        window.click("deck-abort", cx);
        window.render_frame(cx);
        assert!(window.has_active_dialog(cx));
        window.press("enter", cx);
        window.render_frame(cx);
        assert_eq!(
            deck.read(cx).log.last(),
            Some(&ControlDeckAction::ArmUplink(false))
        );

        // Context menu, then the popover.
        window.close_all_dialogs(cx);
        window.right_click("deck-telemetry", cx);
        window.render_frame(cx);
        window.press("escape", cx);
        window.click("deck-details", cx);
        window.render_frame(cx);
        assert!(window.try_find("deck-details-body").is_some());
    })
    .unwrap();
}

#[gpui_kit::test]
fn control_deck_widgets_hand_typed_payloads_to_actions(cx: &mut TestAppContext) {
    #[cfg(feature = "hot-ui")]
    let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(feature = "hot-ui")]
    hot_ui::HotRegistry::global().reset_for_test();

    let (window, deck) = open_deck(cx);
    exercise(cx, window, &deck);
}

#[cfg(feature = "hot-ui")]
fn deck_source() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ui/control_deck.rs");
    std::fs::read_to_string(path).expect("control_deck.rs readable")
}

#[cfg(feature = "hot-ui")]
#[gpui_kit::test]
fn interpreted_control_deck_matches_compiled(cx: &mut TestAppContext) {
    let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::HotRegistry::global().reset_for_test();

    // The file as it is on disk, with a marker that only the interpreted copy carries.
    let src = deck_source().replace(
        ".aria_label(\"Uplink control deck\")",
        ".aria_label(\"Uplink control deck (hot)\")",
    );
    hot_ui::HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        "src/ui/control_deck.rs",
        &src,
    )
    .expect("control deck reloads");

    let (window, deck) = open_deck(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("meridian-control-deck").label(),
            Some("Uplink control deck (hot)")
        );
    })
    .unwrap();
    exercise(cx, window, &deck);
    assert!(
        hot_ui::all_diagnostics().is_empty(),
        "{:?}",
        hot_ui::all_diagnostics()
    );
}

#[cfg(feature = "hot-ui")]
#[gpui_kit::test]
fn interpreted_deck_reports_bad_ids_and_misspelled_kit_methods(cx: &mut TestAppContext) {
    let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::HotRegistry::global().reset_for_test();
    let (window, _deck) = open_deck(cx);

    // A negative index is not an element id (it used to wrap into a huge integer id).
    let src = deck_source().replace("Switch::new(\"deck-arm-switch\")", "Switch::new(0 - 1)");
    hot_ui::HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        "src/ui/control_deck.rs",
        &src,
    )
    .expect("syntax is valid");
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let diag = hot_ui::latest_diagnostic().expect("bad id is a diagnostic");
        assert!(diag.message.contains("element id"), "{diag:?}");
        assert!(diag.line > 0 && diag.col > 0, "{diag:?}");
        // The last good render stays on screen.
        assert!(window.try_find("deck-arm").is_some());
    })
    .unwrap();

    // A misspelled kit method gets a hint from the names the kit registers.
    let src = deck_source().replace(".underline()", ".underlin()");
    hot_ui::HotRegistry::reload_file_for_test(
        env!("CARGO_MANIFEST_DIR"),
        "src/ui/control_deck.rs",
        &src,
    )
    .expect("syntax is valid");
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        let diag = hot_ui::latest_diagnostic().expect("unknown method is a diagnostic");
        assert!(diag.message.contains("underlin"), "{diag:?}");
        assert_eq!(
            diag.hint.as_deref(),
            Some("Did you mean '.underline()'?"),
            "{diag:?}"
        );
    })
    .unwrap();
}
