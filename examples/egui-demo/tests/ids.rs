//! Ids from an integer salt (`ui.push_id(n, ..)`, `ui.make_persistent_id(n)`, `Grid::new(n)`)
//! in interpreted views, against the compiled view's.
//!
//! An interpreted integer has no Rust type: the bridge hashes it as the compiled salt is
//! hashed when its type is `i64`, `isize`, `u64`, `usize` or any narrower unsigned type, or
//! any integer type at all for a value `>= 0` (egui's hasher widens them all to the same 64
//! bits). Below zero, the widths differ: the bridge hashes a negative value that fits in an
//! `i32` as an `i32`, the type of an unsuffixed literal (`ui.push_id(-1, ..)`). So a negative
//! `i8`, `i16`, `i64` or `isize` salt gets another id interpreted than compiled, and so does
//! a negative `i64` below `i32::MIN` stored in anything narrower, and any `i128`/`u128` salt.

#![cfg(feature = "vm")]

mod common;

use egui::{Id, IdSalt, Ui};
use egui_demo::EguiBackend;
use egui_demo::hot_egui::HotSalt;
use hot_ui::{HotEngine, HotVal};

fn int(n: i64) -> HotSalt {
    HotSalt::Int(n)
}

#[test]
fn which_integer_salts_get_the_compiled_id() {
    macro_rules! same {
        ($($ty:ty: $v:expr => $want:expr),* $(,)?) => {$(
            let v: $ty = $v;
            let got = Id::NULL.with(v) == Id::NULL.with(int(v as i64))
                && Id::unique(v) == Id::unique(int(v as i64))
                && IdSalt::new(v) == IdSalt::new(int(v as i64));
            assert_eq!(got, $want, "{} {}", stringify!($ty), v);
        )*};
    }
    same!(
        // Non-negative: every width.
        u8: 5 => true, u16: 5 => true, u32: 5 => true, u64: 5 => true, usize: 5 => true,
        i8: 5 => true, i16: 5 => true, i32: 5 => true, i64: 5 => true, isize: 5 => true,
        u32: u32::MAX => true, i64: i64::MAX => true,
        // Negative: `i32`, the type of an unsuffixed literal.
        i32: -1 => true, i32: i32::MIN => true,
        // The limit: other signed widths below zero.
        i8: -1 => false, i16: -1 => false, i64: -1 => false, isize: -1 => false,
        // Below `i32::MIN` the value is only an `i64`'s: hashed as one.
        i64: i64::MIN => true,
    );
}

/// `(ui.make_persistent_id(n), the id inside ui.push_id(n, ..), the id inside Grid::new(n))`.
fn ids_compiled(ui: &mut Ui, n: i32) -> (Id, Id, Id) {
    let a = ui.make_persistent_id(n);
    let b = ui.push_id(n, |ui| ui.scope_id()).inner;
    let c = egui::Grid::new(n).show(ui, |ui| ui.scope_id()).inner;
    (a, b, c)
}

const IDS_SRC: &str = "pub fn ids(ui: &mut egui::Ui, n: i64) -> (egui::Id, egui::Id, egui::Id) {
    let a = ui.make_persistent_id(n);
    let b = ui.push_id(n, |ui| ui.scope_id()).inner;
    let c = egui::Grid::new(n).show(ui, |ui| ui.scope_id()).inner;
    (a, b, c)
}
";

fn ids_interpreted(ui: &mut Ui, n: i64) -> (Id, Id, Id) {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine.upsert_module("m", IDS_SRC).expect("compiles");
    let backend = EguiBackend::current();
    let v = backend
        .run_view(&engine, "m", "ids", ui, vec![HotVal::Int(n)])
        .unwrap_or_else(|d| panic!("{}", d.one_line()));
    let HotVal::Tuple(t) = v else {
        panic!("not a tuple: {v:?}")
    };
    let id = |h: &HotVal| *h.downcast_opaque::<Id>().expect("an Id");
    (id(&t[0]), id(&t[1]), id(&t[2]))
}

#[test]
fn interpreted_ids_from_integer_literals_match() {
    for n in [0, 7, 100_000, -1, -3, i32::MIN, i32::MAX] {
        // Each in a frame of its own context, so the ids around the view are the same.
        let run = |view: &mut dyn FnMut(&mut Ui) -> (Id, Id, Id)| {
            let ctx = egui::Context::default();
            let mut got = None;
            let out = ctx.run_ui(common::input(0, vec![]), |ui| got = Some(view(ui)));
            common::frame_text_cheap(out);
            got.expect("ran")
        };
        let a = run(&mut |ui| ids_compiled(ui, n));
        let b = run(&mut |ui| ids_interpreted(ui, i64::from(n)));
        assert_eq!(a, b, "salt {n}");
    }
}

/// Defines `$name`, a view returning the list of ids its expressions make, and `$src`, its
/// source.
macro_rules! ids_view {
    ($name:ident, $src:ident, |$ui:ident, $n:ident| [$($e:expr),* $(,)?]) => {
        #[allow(deprecated)] // `Id::new` still works
        fn $name($ui: &mut Ui, $n: i32) -> Vec<u64> {
            vec![$($e.value()),*]
        }
        const $src: &str = concat!(
            "pub fn ids(", stringify!($ui), ": &mut egui::Ui, ", stringify!($n), ": i32) -> Vec<u64> { vec![",
            $(stringify!($e), ".value(),",)* "] }"
        );
    };
}

ids_view!(every_form, EVERY_FORM, |ui, n| [
    egui::Id::unique(n),
    egui::Id::unique("a"),
    egui::Id::unique(("a", n, true, 'c')),
    egui::Id::new(n),
    egui::Id::new("a"),
    egui::IdSalt::new(n),
    egui::IdSalt::new("a"),
    egui::IdSalt::new(("a", n)),
    // A salt of a salt is another salt, and an id in one hashes as the id.
    egui::IdSalt::new(egui::IdSalt::new(n)),
    egui::IdSalt::new(egui::Id::unique(n)),
    egui::Id::unique(egui::IdSalt::new(n)),
    egui::Id::unique("a").with(n),
    egui::Id::unique("a").with(egui::IdSalt::new(n)),
    egui::Id::unique("a").with_salt(egui::IdSalt::new(n)),
    // Where a salt is taken.
    ui.make_persistent_id(egui::IdSalt::new(n)),
    ui.push_id(egui::IdSalt::new(n), |ui| ui.scope_id()).inner,
    ui.push_id((egui::IdSalt::new(n), 1), |ui| ui.scope_id())
        .inner,
    ui.indent(egui::IdSalt::new(n), |ui| ui.scope_id()).inner,
    egui::Grid::new(egui::IdSalt::new(n))
        .show(ui, |ui| ui.scope_id())
        .inner,
    egui::ScrollArea::vertical()
        .id_salt(egui::IdSalt::new(n))
        .show(ui, |ui| ui.scope_id())
        .inner,
    egui::CollapsingHeader::new("h")
        .id_salt(egui::IdSalt::new(n))
        .show(ui, |ui| ui.scope_id())
        .header_response
        .id,
    egui::ComboBox::from_id_salt(egui::IdSalt::new(n))
        .show_ui(ui, |ui| ui.scope_id())
        .response
        .id,
    egui::ComboBox::new(egui::IdSalt::new(n), "l")
        .show_ui(ui, |ui| ui.scope_id())
        .response
        .id,
    egui::Panel::left(egui::IdSalt::new(n))
        .show(ui, |ui| ui.scope_id())
        .inner,
    egui::Panel::top(egui::IdSalt::new(n))
        .show(ui, |ui| ui.scope_id())
        .inner,
    ui.add(egui::TextEdit::singleline(&mut String::new()).id_salt(egui::IdSalt::new(n)))
        .id,
    egui::Area::new(egui::Id::unique(n))
        .show(ui.ctx(), |ui| ui.scope_id())
        .inner,
]);

/// Every way to make an id, and an `IdSalt` everywhere a salt is taken: the same ids compiled
/// and interpreted.
#[test]
fn ids_and_salts_match_wherever_they_are_taken() {
    for n in [0, 7, -1, -3, i32::MIN, i32::MAX] {
        let run = |view: &mut dyn FnMut(&mut Ui) -> Vec<u64>| {
            let ctx = egui::Context::default();
            let mut got = Vec::new();
            for i in 0..2 {
                let out = ctx.run_ui(common::input(i, vec![]), |ui| got = view(ui));
                common::frame_text_cheap(out);
            }
            got
        };
        let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
        engine.upsert_module("m", EVERY_FORM).expect("compiles");
        let compiled = run(&mut |ui| every_form(ui, n));
        let interpreted = run(&mut |ui| {
            let v = EguiBackend::current()
                .run_view(&engine, "m", "ids", ui, vec![HotVal::Int(i64::from(n))])
                .unwrap_or_else(|d| panic!("{}", d.one_line()));
            <Vec<u64> as hot_ui::HotValue>::from_hot(&v).expect("a list of u64")
        });
        for (i, (a, b)) in compiled.iter().zip(&interpreted).enumerate() {
            assert_eq!(a, b, "salt {n}: expression {i} of the list");
        }
        assert_eq!(compiled.len(), interpreted.len());
    }
}

/// `IdSalt` values compare as compiled, and `with_salt` takes nothing else.
#[test]
fn salts_compare_and_with_salt_takes_a_salt() {
    let run = |body: &str| {
        let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
        engine
            .upsert_module(
                "m",
                &format!(
                    "use egui::{{Id, IdSalt}};\npub fn v(ui: &mut egui::Ui) -> bool {{ {body} }}"
                ),
            )
            .expect("compiles");
        let mut got = None;
        let out = egui::Context::default().run_ui(common::input(0, vec![]), |ui| {
            got = Some(EguiBackend::current().run_view(&engine, "m", "v", ui, vec![]));
        });
        common::frame_text_cheap(out);
        got.expect("ran").map_err(|d| d.one_line())
    };
    let is = |body: &str, want: bool| {
        assert!(
            matches!(run(body), Ok(HotVal::Bool(b)) if b == want),
            "{body}"
        );
    };
    is("IdSalt::new(1) == IdSalt::new(1)", true);
    is("IdSalt::new(1) == IdSalt::new(2)", false);
    is("Id::unique(1) == Id::new(1)", true);
    let e = run("Id::unique(1).with_salt(\"a\") == Id::unique(1)").expect_err("not a salt");
    assert!(
        e.contains("`with_salt` expects an IdSalt as argument 1"),
        "{e}"
    );
}
