//! Paths across the modules of a `HotEngine`: a module tree named as a crate's modules are
//! (`crate`, `models`, `models::order`), every form of `use`, and the lifecycle of the links
//! between modules (a module that arrives after the modules that import from it, cycles,
//! replacing and removing a module).

#![cfg(feature = "vm")]

mod common;

use common::*;
use hot_ui::{EvalLimits, HotEngine, HotVal};

fn engine(modules: &[(&str, &str)]) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    for (name, src) in modules {
        if let Err(errs) = e.upsert_module(name, src) {
            panic!("{name}: {errs:?}");
        }
    }
    e
}

fn upsert(e: &mut HotEngine, name: &str, src: &str) {
    if let Err(errs) = e.upsert_module(name, src) {
        panic!("{name}: {errs:?}");
    }
}

const ROOT: &str = r#"
pub const VERSION: i64 = 2;
pub fn app_name() -> String { "shop".to_string() }
pub fn total() -> i64 { models::order::line_total(3) + crate::models::BASE + self::VERSION }
"#;

const MODELS: &str = r#"
pub const BASE: i64 = 100;
pub fn base() -> i64 { self::order::line_total(1) + super::VERSION + crate::VERSION }
pub fn label() -> String { order::label() }
"#;

const ORDER: &str = r#"
use super::BASE;
use crate::app_name;
pub fn line_total(n: i64) -> i64 { n * BASE }
pub fn label() -> String { format!("{} v{}", app_name(), super::super::VERSION) }
"#;

#[test]
fn a_module_tree_resolves_crate_self_and_super() {
    let e = engine(&[
        ("crate", ROOT),
        ("models", MODELS),
        ("models::order", ORDER),
    ]);
    assert_eq!(show_data(&e, "crate", "total"), "402");
    assert_eq!(show_data(&e, "models", "base"), "104");
    assert_eq!(show_data(&e, "models", "label"), "\"shop v2\"");
    assert_eq!(show_data(&e, "models::order", "label"), "\"shop v2\"");
}

const SHAPES: &str = r#"
pub const TAX: i64 = 7;
#[derive(Default, Clone, Debug)]
pub struct Order { pub id: u64, pub qty: i64 }
impl Order {
    pub const LIMIT: i64 = 9;
    pub fn new(id: u64) -> Order { Order { id, qty: 1 } }
    pub fn total(&self) -> i64 { self.qty * TAX }
}
#[derive(Default, Clone, Debug, PartialEq)]
pub enum Status { #[default] Open, Ready(i64), Shipped { at: i64 } }
pub struct Point(pub i64, pub i64);
pub fn double(x: i64) -> i64 { x * 2 }
pub type Qty = i64;
"#;

const PRELUDE: &str = r#"
pub use crate::shapes::{Order, Status as State};
pub use crate::shapes::double as twice;
pub use super::shapes::TAX;
"#;

const USES: &str = r#"
use crate::shapes::{self, Order as O, Point, Status::{self, Open}};
use crate::shapes::double;
use prelude::*;
use crate::shapes::Status::*;

pub fn calls() -> (i64, i64, i64, i64) { (double(2), twice(3), shapes::double(4), crate::shapes::double(5)) }
pub fn consts() -> (i64, i64, i64, i64) { (TAX, shapes::TAX, O::LIMIT, shapes::Order::LIMIT) }
pub fn assoc() -> (u64, i64, u64) { let o = O::new(5); (o.id, o.total(), Order::new(6).id) }
pub fn literal() -> (u64, i64) { let o = O { id: 3, qty: 4 }; (o.id, o.total()) }
pub fn literal_rest() -> (u64, i64) { let o = Order { id: 8, ..Default::default() }; (o.id, o.qty) }
pub fn defaults() -> (u64, String) { (O::default().id, format!("{:?}", State::default())) }
pub fn variants() -> Vec<String> {
    vec![Open, State::Ready(2), Ready(3), Status::Shipped { at: 4 }, Shipped { at: 5 }]
        .iter()
        .map(|s| match s {
            Open => "open".to_string(),
            State::Ready(n) => format!("ready {n}"),
            Shipped { at } => format!("shipped {at}"),
        })
        .collect()
}
pub fn renamed_patterns() -> (bool, bool) {
    let s = State::Ready(1);
    (matches!(s, State::Ready(_)), matches!(State::Shipped { at: 1 }, Status::Shipped { .. }))
}
pub fn tuple_struct() -> i64 { let p = Point(3, 4); p.0 + p.1 }
pub fn struct_pattern() -> i64 { match O::new(2) { O { id, .. } => id as i64 } }
"#;

#[test]
fn every_form_of_use_resolves_as_rust_does() {
    let e = engine(&[("shapes", SHAPES), ("prelude", PRELUDE), ("uses", USES)]);
    assert_eq!(e.compile_all("uses").map_err(|d| format!("{d:?}")), Ok(10));
    assert_eq!(show_data(&e, "uses", "calls"), "(4, 6, 8, 10)");
    assert_eq!(show_data(&e, "uses", "consts"), "(7, 7, 9, 9)");
    assert_eq!(show_data(&e, "uses", "assoc"), "(5, 7, 6)");
    assert_eq!(show_data(&e, "uses", "literal"), "(3, 28)");
    assert_eq!(show_data(&e, "uses", "literal_rest"), "(8, 0)");
    assert_eq!(show_data(&e, "uses", "defaults"), "(0, \"Open\")");
    assert_eq!(
        show_data(&e, "uses", "variants"),
        "[\"open\", \"ready 2\", \"ready 3\", \"shipped 4\", \"shipped 5\"]"
    );
    assert_eq!(show_data(&e, "uses", "renamed_patterns"), "(true, true)");
    assert_eq!(show_data(&e, "uses", "tuple_struct"), "7");
    assert_eq!(show_data(&e, "uses", "struct_pattern"), "2");
}

#[test]
fn a_struct_built_through_an_import_is_the_declared_type() {
    let e = engine(&[
        ("shapes", SHAPES),
        (
            "app",
            "use shapes::Order as O;\npub fn make() -> O { O { id: 1, qty: 2 } }\n",
        ),
    ]);
    let built = call_data(&e, "app", "make", vec![]).unwrap();
    let HotVal::Struct(s) = &built else {
        panic!("{built:?}")
    };
    let declared = e.with_types(|t| t.lookup("shapes", "Order")).unwrap();
    assert_eq!(s.shape().map(|sh| sh.type_id), Some(declared.0));
}

const A_CYCLE: &str = r#"
use b::pong;
pub fn ping(n: i64) -> i64 { if n == 0 { 0 } else { 1 + pong(n - 1) } }
pub fn start() -> i64 { ping(5) }
"#;

const B_CYCLE: &str = r#"
use a::ping;
pub fn pong(n: i64) -> i64 { if n == 0 { 0 } else { 10 + ping(n - 1) } }
pub fn start() -> i64 { pong(5) }
"#;

#[test]
fn modules_that_import_each_other_resolve_in_either_order() {
    for order in [
        [("a", A_CYCLE), ("b", B_CYCLE)],
        [("b", B_CYCLE), ("a", A_CYCLE)],
    ] {
        let e = engine(&order);
        assert_eq!(show_data(&e, "a", "start"), "23");
        assert_eq!(show_data(&e, "b", "start"), "32");
        assert_eq!(e.compile_all("a").map_err(|d| format!("{d:?}")), Ok(2));
    }
}

#[test]
fn an_import_cycle_is_a_diagnostic_at_the_use() {
    let a = "pub use b::x;\npub fn f() -> i64 { x() }\n";
    let b = "pub use a::x;\n";
    let e = engine(&[("a", a), ("b", b)]);
    let d = fails_data(&e, "a", "f");
    assert!(d.message.contains("cycle"), "{d}");
    let errs = e.compile_all("a").unwrap_err();
    assert!(
        errs.iter()
            .any(|d| d.message.contains("cycle") && d.line == 1),
        "{errs:?}"
    );
}

const APP: &str = r#"
use models::Order;
use models::n;
pub fn count() -> i64 { n() }
pub fn make() -> u64 { Order::new(4).id }
pub fn literal() -> u64 { Order { id: 2, qty: 1 }.id }
pub fn method(o: Order) -> i64 { o.total() }
"#;

const MODELS_V1: &str = r#"
pub fn n() -> i64 { 1 }
#[derive(Default)]
pub struct Order { pub id: u64, pub qty: i64 }
impl Order {
    pub fn new(id: u64) -> Order { Order { id, qty: 1 } }
    pub fn total(&self) -> i64 { self.qty }
}
"#;

const MODELS_V2: &str = r#"
pub fn n() -> i64 { 2 }
#[derive(Default)]
pub struct Order { pub id: u64, pub qty: i64, pub note: String }
impl Order {
    pub fn new(id: u64) -> Order { Order { id: id * 10, qty: 3, note: String::new() } }
    pub fn total(&self) -> i64 { self.qty * 100 }
}
"#;

#[test]
fn a_module_upserted_before_its_imports_arrive_resolves_once_they_do() {
    let mut e = engine(&[("app", APP)]);
    let d = fails_data(&e, "app", "count");
    assert!(d.message.contains("`n`"), "{d}");
    let hint = d.hint.clone().unwrap_or_default();
    assert!(
        hint.contains("models::n") && hint.contains("no module `models`"),
        "{d:?}"
    );
    upsert(&mut e, "models", MODELS_V1);
    // No re-upsert of `app`.
    assert_eq!(show_data(&e, "app", "count"), "1");
    assert_eq!(show_data(&e, "app", "make"), "4");
    assert_eq!(show_data(&e, "app", "literal"), "2");
}

#[test]
fn replacing_a_module_relinks_the_modules_that_import_from_it() {
    let mut e = engine(&[("models", MODELS_V1), ("app", APP)]);
    // Run each twice so whatever a call site remembers is in place.
    for _ in 0..2 {
        assert_eq!(show_data(&e, "app", "count"), "1");
        assert_eq!(show_data(&e, "app", "make"), "4");
        assert_eq!(show_data(&e, "app", "literal"), "2");
    }
    let o = call_data(&e, "app", "make", vec![]).unwrap();
    assert_eq!(o, HotVal::Int(4));
    upsert(&mut e, "models", MODELS_V2);
    for _ in 0..2 {
        assert_eq!(show_data(&e, "app", "count"), "2");
        assert_eq!(show_data(&e, "app", "make"), "40");
        // The literal is checked against the new declaration.
        let d = fails_data(&e, "app", "literal");
        assert!(d.message.contains("missing field `note` in `Order`"), "{d}");
    }
    let order = call_data(&e, "models", "Order::new", vec![HotVal::Int(1)]).unwrap();
    assert_eq!(
        call_data(&e, "app", "method", vec![order]).map(|v| format!("{v:?}")),
        Ok("300".to_string())
    );
    // A removed item is a diagnostic again, until it comes back.
    upsert(&mut e, "models", "pub fn m() -> i64 { 3 }");
    let d = fails_data(&e, "app", "count");
    assert!(
        d.message.contains("models") && d.message.contains("`n`"),
        "{d}"
    );
    upsert(&mut e, "models", MODELS_V1);
    assert_eq!(show_data(&e, "app", "count"), "1");
}

#[test]
fn removing_a_module_unlinks_it() {
    let mut e = engine(&[("models", MODELS_V1), ("app", APP)]);
    assert_eq!(show_data(&e, "app", "count"), "1");
    assert!(e.remove_module("models"));
    assert!(!e.remove_module("models"));
    assert!(!e.module_names().contains(&"models".to_string()));
    assert!(e.with_types(|t| t.lookup("models", "Order")).is_none());
    let d = fails_data(&e, "app", "count");
    assert!(
        d.hint.unwrap_or_default().contains("no module `models`"),
        "{}",
        d.message
    );
    upsert(&mut e, "models", MODELS_V1);
    assert_eq!(show_data(&e, "app", "count"), "1");
}

#[test]
fn paths_that_do_not_resolve_are_diagnostics_at_their_place() {
    let src = r#"use crate::nowhere::thing;
use shapes::Missing;
pub fn a() -> i64 { crate::shapes::missing() }
pub fn b() -> i64 { self::double(1) }
pub fn c() -> i64 { super::super::x() }
pub fn d() -> i64 { inner::f() }
mod inner { pub fn f() -> i64 { 1 } }
pub fn e() -> i64 { shapes::TAX::x }
pub fn g() -> i64 { thing() }
"#;
    let e = engine(&[("shapes", SHAPES), ("m", src)]);
    let cases = [
        ("a", "crate::shapes::missing()", "has no `missing`"),
        ("b", "self::double(1)", "has no `double`"),
        ("c", "super::super::x()", "too many `super`"),
        ("d", "inner::f()", "inline `mod`"),
        ("e", "shapes::TAX::x", "is not a module or a type"),
        ("g", "thing()", "nowhere"),
    ];
    for (f, needle, says) in cases {
        let d = fails_data(&e, "m", f);
        assert!(d.message.contains(says), "{f}: {d}");
        assert_eq!((d.line, d.col), place_of(src, needle), "{f}: {d}");
    }
    // `compile_all` reports the imports that do not resolve, at the `use`.
    let errs = e.compile_all("m").unwrap_err();
    let at = |needle: &str| {
        let (line, col) = place_of(src, needle);
        errs.iter()
            .find(|d| d.line == line && d.col == col)
            .unwrap_or_else(|| panic!("no diagnostic at `{needle}`: {errs:?}"))
            .message
            .clone()
    };
    assert!(at("thing;").contains("unresolved import `crate::nowhere::thing`"));
    assert!(at("Missing;").contains("unresolved import `shapes::Missing`"));
}

#[test]
fn a_use_inside_a_function_applies_to_the_module() {
    let src = r#"
pub fn f() -> i64 {
    use crate::shapes::double;
    use std::fmt::Write;
    double(21)
}
pub fn double() -> i64 { 0 }
"#;
    let ok =
        "pub fn f() -> i64 { use crate::shapes::{double, Order}; double(Order::new(4).id as i64) }";
    let e = engine(&[("shapes", SHAPES), ("ok", ok), ("shadow", src)]);
    assert_eq!(show_data(&e, "ok", "f"), "8");
    let errs = e.compile_all("shadow").unwrap_err();
    let (line, col) = place_of(src, "double;");
    assert!(
        errs.iter()
            .any(|d| d.line == line && d.col == col && d.message.contains("shadows")),
        "{errs:?}"
    );
}

#[test]
fn the_type_registry_resolves_names_through_imports() {
    let types = r#"
#[derive(Default)]
pub struct Line { pub sku: String, pub qty: u32 }
pub type Sku = String;
"#;
    let cart = r#"
use crate::types::{Line, Sku as Code};
use crate::types as t;
#[derive(Default)]
pub struct Cart { pub lines: Vec<Line>, pub first: Line, pub code: Code }
"#;
    let e = engine(&[("types", types), ("cart", cart)]);
    e.with_types(|reg| {
        let line = reg.lookup("types", "Line");
        assert!(line.is_some());
        assert_eq!(reg.lookup("cart", "Line"), line);
        assert_eq!(reg.lookup("cart", "t::Line"), line);
        assert_eq!(reg.lookup("cart", "crate::types::Line"), line);
        assert_eq!(reg.lookup("cart", "Nope"), None);
        assert!(reg.alias("cart", "Code").is_some());
        let cart = reg.lookup("cart", "Cart").unwrap();
        assert_eq!(
            reg.default_value(cart).map(|v| format!("{v:?}")),
            Some("Cart { lines: [], first: Line { sku: \"\", qty: 0 }, code: \"\" }".to_string())
        );
    });
}

#[test]
fn migrating_a_value_reads_field_types_through_imports() {
    let types_v1 = "#[derive(Default)]\npub struct Line { pub qty: u32 }\n";
    let types_v2 = "#[derive(Default)]\npub struct Line { pub qty: u32, pub note: String }\n";
    let cart_v1 = "use crate::types::Line;\n#[derive(Default)]\npub struct Cart { pub first: Line }\npub fn make() -> Cart { Cart { first: Line { qty: 3 } } }\n";
    let cart_v2 = "use crate::types::Line;\n#[derive(Default)]\npub struct Cart { pub first: Line, pub extra: Line }\n";
    let mut e = engine(&[("types", types_v1), ("cart", cart_v1)]);
    let v = call_data(&e, "cart", "make", vec![]).unwrap();
    upsert(&mut e, "types", types_v2);
    upsert(&mut e, "cart", cart_v2);
    let migrated = e.with_types(|t| t.migrate_checked(&v));
    assert_eq!(
        migrated.map(|v| v.map(|v| format!("{v:?}"))),
        Ok(Some(
            "Cart { first: Line { qty: 3, note: \"\" }, extra: Line { qty: 0, note: \"\" } }"
                .to_string()
        ))
    );
}

/// A module compiled before another declared a method with a built-in's name calls that method
/// once it is there, and the built-in ones in it stay what they are, also when it goes again.
#[test]
fn a_method_with_a_built_in_name_that_arrives_later_is_called() {
    let uses = r#"
use crate::shapes::mk;
pub fn ours() -> i64 { let mut z = mk(); let mut c = || z.update(3); c(); c(); z.n }
pub fn strings() -> String { let mut s = String::from("a"); let mut c = || s.push('b'); c(); c(); s }
"#;
    let without = "pub struct Z { pub n: i64 }\npub fn mk() -> Z { Z { n: 1 } }\n";
    let with = format!(
        "{without}impl Z {{ pub fn update(&mut self, k: i64) {{ self.n += k; }} \
         pub fn push(&mut self, c: char) {{ self.n += 100; }} }}"
    );
    let mut e = engine(&[("shapes", without), ("uses", uses)]);
    for _ in 0..2 {
        assert_eq!(show_data(&e, "uses", "strings"), "\"abb\"");
        fails_data(&e, "uses", "ours");
        upsert(&mut e, "shapes", &with);
        assert_eq!(show_data(&e, "uses", "strings"), "\"abb\"");
        assert_eq!(show_data(&e, "uses", "ours"), "7");
        upsert(&mut e, "shapes", without);
    }
}

/// A method whose receiver is behind a pointer does not run: the call says why, by its form.
#[test]
fn a_receiver_behind_a_pointer_is_refused() {
    for form in [
        "Box<Self>",
        "Rc<Self>",
        "std::sync::Arc<Self>",
        "Pin<&mut Self>",
        "&Rc<Self>",
        "Box<Z>",
    ] {
        let src = format!(
            "pub struct Z {{ pub n: i64 }}\nimpl Z {{\n    pub fn a(self: {form}) -> i64 {{ 1 }}\n}}\n\
             pub fn f() -> i64 {{ let z = Z {{ n: 1 }}; z.a() }}"
        );
        let e = engine(&[("m", &src)]);
        let d = fails_data(&e, "m", "f");
        let said = d.message.replace(' ', "");
        let want = format!("`self:{}`", form.replace(' ', ""));
        assert!(said.contains("`Z::a`cannotrunhere"), "{form}: {d}");
        assert!(said.contains(&want), "{form}: {d}");
    }
}

/// What a subtraction from an empty list's length says.
#[test]
fn a_length_that_goes_below_zero_is_a_diagnostic() {
    let e = engine(&[(
        "m",
        "pub fn f() -> i64 { let v: Vec<i64> = vec![]; let mut t = 0; for _ in 0..v.len() - 1 { t += 1; } t }\n\
         pub fn g() -> i64 { let v: Vec<i64> = vec![]; let n = v.iter().count(); (|| n - 1)() as i64 }",
    )]);
    for f in ["f", "g"] {
        let d = fails_data(&e, "m", f);
        assert!(d.message.contains("subtraction from a length"), "{f}: {d}");
        assert!(d.message.contains("saturating_sub"), "{f}: {d}");
    }
}
