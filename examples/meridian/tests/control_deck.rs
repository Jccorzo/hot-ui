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

/// Clicks Sync twice: nothing changes until the background timer fires, then the async
/// callback has bumped the keyed counter once per click.
fn sync_twice(cx: &mut TestAppContext, window: AnyWindowHandle) {
    let label = |cx: &mut TestAppContext| {
        cx.update_window(window, |_, window, cx| {
            window.render_frame(cx);
            window.find("deck-sync").label().map(str::to_string)
        })
        .unwrap()
    };
    assert_eq!(label(cx).as_deref(), Some("Synced 0"));
    cx.update_window(window, |_, window, cx| {
        window.click("deck-sync", cx);
        window.click("deck-sync", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        label(cx).as_deref(),
        Some("Synced 0"),
        "the timer has not fired"
    );
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(300));
    cx.run_until_parked();
    assert_eq!(label(cx).as_deref(), Some("Synced 2"));
}

#[gpui_kit::test]
fn the_sync_button_counts_after_its_async_step(cx: &mut TestAppContext) {
    #[cfg(feature = "hot-ui")]
    let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    #[cfg(feature = "hot-ui")]
    hot_ui::HotRegistry::global().reset_for_test();

    let (window, _deck) = open_deck(cx);
    sync_twice(cx, window);
}

#[cfg(feature = "hot-ui")]
#[gpui_kit::test]
fn the_interpreted_sync_button_counts_after_its_async_step(cx: &mut TestAppContext) {
    let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::HotRegistry::global().reset_for_test();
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

    let (window, _deck) = open_deck(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("meridian-control-deck").label(),
            Some("Uplink control deck (hot)")
        );
    })
    .unwrap();
    sync_twice(cx, window);
    assert!(
        hot_ui::all_diagnostics().is_empty(),
        "{:?}",
        hot_ui::all_diagnostics()
    );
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

#[cfg(feature = "hot-ui")]
#[gpui_kit::test]
fn a_runaway_loop_after_a_reload_keeps_the_previous_frame(cx: &mut TestAppContext) {
    let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::HotRegistry::global().reset_for_test();
    let reload = |src: &str| {
        hot_ui::HotRegistry::reload_file_for_test(
            env!("CARGO_MANIFEST_DIR"),
            "src/ui/control_deck.rs",
            src,
        )
    };

    // A good interpreted version renders first.
    let good = deck_source().replace(
        ".aria_label(\"Uplink control deck\")",
        ".aria_label(\"Uplink control deck (hot)\")",
    );
    reload(&good).expect("control deck reloads");
    let (window, _deck) = open_deck(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("meridian-control-deck").label(),
            Some("Uplink control deck (hot)")
        );
    })
    .unwrap();

    // The next save loops forever before it builds anything.
    let spinning = good.replace(
        "    let margin = props.link_margin_pct as f32;",
        "    let mut spin = 0;\n    while spin >= 0 { spin += 1; }\n    let margin = props.link_margin_pct as f32;",
    );
    let loop_line = spinning
        .lines()
        .position(|l| l.contains("while spin >= 0"))
        .expect("loop inserted") as u32
        + 1;
    reload(&spinning).expect("the loop parses and lowers");
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("meridian-control-deck").label(),
            Some("Uplink control deck (hot)"),
            "the previous frame stays on screen"
        );
        let diag = hot_ui::latest_diagnostic().expect("the limit is reported");
        assert!(diag.message.contains("render fuel"), "{diag:?}");
        assert_eq!(diag.line, loop_line, "{diag:?}");
        assert!(diag.file.ends_with("control_deck.rs"), "{diag:?}");
    })
    .unwrap();

    // Fixing the file clears the report and renders the new version.
    let fixed = deck_source().replace(
        ".aria_label(\"Uplink control deck\")",
        ".aria_label(\"Uplink control deck (fixed)\")",
    );
    reload(&fixed).expect("fixed deck reloads");
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(
            window.find("meridian-control-deck").label(),
            Some("Uplink control deck (fixed)")
        );
    })
    .unwrap();
    assert!(
        hot_ui::all_diagnostics().is_empty(),
        "{:?}",
        hot_ui::all_diagnostics()
    );
}

/// The control deck with a keyed `DeckNote` declared in the file: `fields` is the struct's
/// field list and `label` the expression its aria label shows.
#[cfg(feature = "hot-ui")]
fn deck_with_note(fields: &str, label: &str) -> String {
    let src = deck_source()
        .replace(
            "    let _ = window;\n",
            "    let note = window.use_keyed_state(\"deck-note\", cx, |_, _| DeckNote::default());\n    \
             let note_now = note.read(cx).clone();\n    let note_cb = note.clone();\n",
        )
        .replace(
            ".aria_label(\"Uplink control deck\")",
            &format!(
                ".aria_label({label})\n        .child(div().id(\"deck-note\").test_support().child(\"note\").on_click(move |_, _w, cx| {{ \
                 note_cb.update(cx, |n, cx| {{ n.clicks += 1; cx.notify(); }}); }}))"
            ),
        );
    format!("{src}\n#[derive(Clone, Default)]\nstruct DeckNote {{ {fields} }}\n")
}

#[cfg(feature = "hot-ui")]
#[gpui_kit::test]
fn keyed_state_survives_a_reload_that_adds_a_field_to_its_struct(cx: &mut TestAppContext) {
    let _guard = REGISTRY_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    hot_ui::HotRegistry::global().reset_for_test();
    let reload = |src: &str| {
        hot_ui::HotRegistry::reload_file_for_test(
            env!("CARGO_MANIFEST_DIR"),
            "src/ui/control_deck.rs",
            src,
        )
        .expect("control deck reloads")
    };
    reload(&deck_with_note(
        "clicks: i64",
        "format!(\"deck {}\", note_now.clicks)",
    ));
    let (window, _deck) = open_deck(cx);
    cx.update_window(window, |_, window, cx| {
        window.render_frame(cx);
        window.click("deck-note", cx);
        window.render_frame(cx);
        window.click("deck-note", cx);
        window.render_frame(cx);
        assert_eq!(window.find("meridian-control-deck").label(), Some("deck 2"));
    })
    .unwrap();

    // The struct gains a field in the watched file: the count survives, the new field takes
    // its default, and nothing is reported.
    reload(&deck_with_note(
        "clicks: i64, tag: String",
        "format!(\"deck {} [{}]\", note_now.clicks, note_now.tag)",
    ));
    cx.update_window(window, |_, window, cx| {
        window.refresh();
        window.render_frame(cx);
        assert_eq!(
            window.find("meridian-control-deck").label(),
            Some("deck 2 []")
        );
        window.click("deck-note", cx);
        window.render_frame(cx);
        assert_eq!(
            window.find("meridian-control-deck").label(),
            Some("deck 3 []")
        );
    })
    .unwrap();
    assert!(
        hot_ui::all_diagnostics().is_empty(),
        "{:?}",
        hot_ui::all_diagnostics()
    );
}
