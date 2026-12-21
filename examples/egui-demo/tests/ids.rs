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

use egui::{Id, Ui};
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
                && Id::unique(v) == Id::unique(int(v as i64));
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
