//! The embedded engine on its own (`vm` feature): modules from source with declared types,
//! defaults, redefinition and migration, cross-module calls, the sandbox, every runtime trap and
//! limit, operand overflow, and the disassembler.

#![cfg(feature = "vm")]

use std::rc::Rc;

use hot_ui::{
    CompileConfig, Ctx, EvalLimits, HostTable, HotDiagnostic, HotEngine, HotVal, LocalStateHandle,
    RtVal, UiBackend,
};

/// A backend without UI: values only. Elements are the debug text of the value.
#[derive(Clone)]
struct Data(Rc<HostTable<Data>>);

impl Data {
    fn new() -> Self {
        Data(Rc::new(HostTable::new()))
    }
}

impl UiBackend for Data {
    type Window = ();
    type Cx = ();
    type Node = ();
    type Element = String;
    type State = ();

    fn host(&self) -> &HostTable<Self> {
        &self.0
    }
    fn call_fn(
        &self,
        _: &[String],
        _: Vec<RtVal<Self>>,
        _: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        Ok(None)
    }
    fn node_method(
        &self,
        _: (),
        m: &str,
        _: Vec<RtVal<Self>>,
        _: &mut Ctx<'_, Self>,
    ) -> Result<RtVal<Self>, String> {
        Err(format!("unknown method `.{m}()`"))
    }
    fn value_method(
        &self,
        _: &HotVal,
        _: &str,
        _: Vec<RtVal<Self>>,
        _: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        Ok(None)
    }
    fn known_methods(&self) -> Vec<&'static str> {
        Vec::new()
    }
    fn into_element(&self, v: RtVal<Self>, _: &mut Ctx<'_, Self>) -> Result<String, String> {
        Ok(format!("{:?}", v.as_hot()))
    }
    fn empty_element(&self, _: &mut Ctx<'_, Self>) -> String {
        String::new()
    }
    fn use_keyed_state(&self, _: &LocalStateHandle, _: HotVal, _: &mut Ctx<'_, Self>) {}
    fn read_state(&self, _: &(), _: &mut Ctx<'_, Self>) -> HotVal {
        HotVal::Unit
    }
    fn write_state(&self, _: &(), _: HotVal, _: bool, _: &mut Ctx<'_, Self>) {}
    fn error_element(&self, d: &HotDiagnostic, _: &mut Ctx<'_, Self>) -> String {
        d.one_line()
    }
}

fn engine() -> HotEngine {
    HotEngine::new(EvalLimits::DEFAULT)
}

fn call(e: &HotEngine, module: &str, f: &str, args: Vec<HotVal>) -> Result<HotVal, HotDiagnostic> {
    let args = args.into_iter().map(RtVal::Data).collect();
    e.call(&Data::new(), module, f, args, None, None, &mut ())
        .map(|v| v.into_hot().unwrap_or(HotVal::Unit))
}

fn show(e: &HotEngine, module: &str, f: &str) -> String {
    match call(e, module, f, Vec::new()) {
        Ok(v) => format!("{v:?}"),
        Err(d) => panic!("{f} failed: {d}"),
    }
}

fn fails(e: &HotEngine, module: &str, f: &str) -> HotDiagnostic {
    match call(e, module, f, Vec::new()) {
        Ok(v) => panic!("{f} returned {v:?} instead of failing"),
        Err(d) => d,
    }
}

const SHAPES: &str = r#"
pub type Points = Vec<i64>;
pub const SCALE: i64 = 3;

#[derive(Clone, Debug, Default)]
pub struct Order {
    pub id: i64,
    pub label: String,
    pub lines: Points,
}

#[derive(Clone, Debug, Default)]
pub enum Status {
    #[default]
    Draft,
    Paid(i64),
    Shipped { carrier: String, days: i64 },
}

impl Order {
    pub const PREFIX: &'static str = "order";
    pub fn new(id: i64) -> Self {
        Order { id, label: format!("{}-{id}", Self::PREFIX), lines: vec![1, 2, 3] }
    }
    pub fn total(&self) -> i64 {
        self.lines.iter().sum::<i64>() * SCALE
    }
}

fn describe(s: &Status) -> String {
    match s {
        Status::Draft => "draft".to_string(),
        Status::Paid(n) => format!("paid {n}"),
        Status::Shipped { carrier, days } => format!("{carrier} in {days}"),
    }
}

pub fn demo() -> (i64, String, Vec<String>) {
    let o = Order::new(7);
    let statuses = vec![Status::Draft, Status::Paid(12), Status::Shipped { carrier: "post".into(), days: 2 }];
    (o.total(), o.label.clone(), statuses.iter().map(|s| describe(s)).collect())
}

pub fn defaults() -> (Order, Order, Status) {
    let blank = Order::default();
    let partial = Order { id: 9, ..Default::default() };
    (blank, partial, Status::default())
}
"#;

#[test]
fn a_module_declares_structs_enums_impls_consts_and_aliases() {
    let mut e = engine();
    e.upsert_module("shop", SHAPES).expect("compiles");
    assert_eq!(
        show(&e, "shop", "demo"),
        r#"(18, "order-7", ["draft", "paid 12", "post in 2"])"#
    );
    e.with_types(|t| {
        let id = t.lookup("shop", "Order").expect("Order is declared");
        let def = t.get(id).unwrap();
        assert!(def.derives_default);
        assert!(t.lookup("shop", "Status").is_some());
    });
}

#[test]
fn trait_impls_are_method_bundles_and_self_names_the_type() {
    let mut e = engine();
    e.upsert_module(
        "m",
        r#"
pub trait Render { fn render(&self) -> String; }
pub struct Badge { pub text: String, pub count: i64 }
impl Badge {
    pub fn new(text: &str) -> Self { Self { text: text.to_string(), count: 1 } }
    pub fn bump(mut self) -> Self { self.count += 1; self }
}
impl Render for Badge {
    fn render(&self) -> String { format!("{} x{}", self.text, self.count) }
}
pub fn run() -> String { Badge::new("new").bump().bump().render() }
"#,
    )
    .unwrap();
    assert_eq!(show(&e, "m", "run"), r#""new x3""#);
    assert_eq!(e.compile_all("m"), Ok(4));
}

#[test]
fn default_derivation_and_struct_update_from_default() {
    let mut e = engine();
    e.upsert_module("shop", SHAPES).unwrap();
    assert_eq!(
        show(&e, "shop", "defaults"),
        r#"(Order { id: 0, label: "", lines: [] }, Order { id: 9, label: "", lines: [] }, Draft)"#
    );
}

#[test]
fn redefining_a_type_gives_a_new_id_and_migrates_by_field_name() {
    let mut e = engine();
    e.upsert_module("m", "pub struct Card { pub title: String, pub n: i64 }\npub fn make() -> Card { Card { title: \"a\".into(), n: 5 } }")
        .unwrap();
    let old_id = e.with_types(|t| t.lookup("m", "Card").unwrap());
    let old = call(&e, "m", "make", vec![]).unwrap();

    // Same declaration: same id.
    e.upsert_module("m", "pub struct Card { pub title: String, pub n: i64 }\npub fn make() -> Card { Card { title: \"a\".into(), n: 5 } }")
        .unwrap();
    assert_eq!(e.with_types(|t| t.lookup("m", "Card").unwrap()), old_id);

    // Fields reordered, one removed, one added with a default.
    e.upsert_module(
        "m",
        "#[derive(Default)]\npub struct Card { pub n: i64, pub done: bool, pub title: String }\npub fn read(c: Card) -> (i64, String) { (c.n, c.title.clone()) }",
    )
    .unwrap();
    let new_id = e.with_types(|t| t.lookup("m", "Card").unwrap());
    assert_ne!(new_id, old_id);
    assert_eq!(
        e.with_types(|t| t.get(old_id).unwrap().superseded_by()),
        Some(new_id)
    );

    let migrated = e.migrate_value(&old);
    let HotVal::Struct(s) = &migrated else {
        panic!("{migrated:?}")
    };
    let names: Vec<&str> = s.fields.iter().map(|(n, _)| &**n).collect();
    assert_eq!(names, ["n", "done", "title"]);
    assert_eq!(s.fields[0].1, HotVal::Int(5));
    assert_eq!(s.fields[1].1, HotVal::Bool(false));
}

#[test]
fn indexed_field_reads_never_read_the_wrong_slot_after_a_redefinition() {
    let mut e = engine();
    e.upsert_module(
        "m",
        "pub struct P { pub a: i64, pub b: i64 }\npub fn make() -> P { P { a: 1, b: 2 } }\npub fn get_b(p: P) -> i64 { p.b }\npub fn local_b() -> i64 { let p = P { a: 10, b: 20 }; p.b }",
    )
    .unwrap();
    let old = call(&e, "m", "make", vec![]).unwrap();
    // Warm the inline cache with the old shape.
    assert_eq!(
        call(&e, "m", "get_b", vec![old.clone()]).unwrap(),
        HotVal::Int(2)
    );
    e.upsert_module(
        "m",
        "pub struct P { pub b: i64, pub a: i64 }\npub fn make() -> P { P { a: 3, b: 4 } }\npub fn get_b(p: P) -> i64 { p.b }\npub fn local_b() -> i64 { let p = P { a: 10, b: 20 }; p.b }",
    )
    .unwrap();
    let new = call(&e, "m", "make", vec![]).unwrap();
    // Old-shaped and new-shaped values through the same (statically typed) read.
    assert_eq!(
        call(&e, "m", "get_b", vec![old.clone()]).unwrap(),
        HotVal::Int(2)
    );
    assert_eq!(
        call(&e, "m", "get_b", vec![new.clone()]).unwrap(),
        HotVal::Int(4)
    );
    assert_eq!(call(&e, "m", "get_b", vec![old]).unwrap(), HotVal::Int(2));
    assert_eq!(show(&e, "m", "local_b"), "20");
    // A plain struct value without a shape reads by name too.
    let plain = HotVal::new_struct(
        "P",
        vec![("a".into(), HotVal::Int(8)), ("b".into(), HotVal::Int(9))],
    );
    assert_eq!(call(&e, "m", "get_b", vec![plain]).unwrap(), HotVal::Int(9));
}

#[test]
fn same_named_types_in_two_modules_stay_apart() {
    let mut e = engine();
    e.upsert_module("a", "#[derive(Default)]\npub struct Theme { pub accent: i64 }\npub fn make() -> Theme { Theme::default() }").unwrap();
    e.upsert_module("b", "#[derive(Default)]\npub struct Theme { pub name: String, pub dark: bool }\npub fn make() -> Theme { Theme::default() }").unwrap();
    let ida = e.with_types(|t| t.lookup("a", "Theme").unwrap());
    let idb = e.with_types(|t| t.lookup("b", "Theme").unwrap());
    assert_ne!(ida, idb);
    assert!(show(&e, "a", "make").contains("accent"));
    assert!(show(&e, "b", "make").contains("dark"));
}

#[test]
fn modules_call_each_other_by_path_and_through_use() {
    let mut e = engine();
    e.upsert_module(
        "theme",
        "pub const GAP: i64 = 4;\npub fn accent(n: i64) -> i64 { n * 100 }",
    )
    .unwrap();
    e.upsert_module(
        "view",
        "use theme::accent;\nuse theme::GAP as SPACE;\npub fn run() -> (i64, i64, i64, i64) { (accent(2), theme::accent(3), theme::GAP, SPACE) }",
    )
    .unwrap();
    assert_eq!(show(&e, "view", "run"), "(200, 300, 4, 4)");
    // Replacing the callee is seen by the caller without recompiling it.
    e.upsert_module(
        "theme",
        "pub const GAP: i64 = 8;\npub fn accent(n: i64) -> i64 { n + 1 }",
    )
    .unwrap();
    assert_eq!(show(&e, "view", "run"), "(3, 4, 8, 8)");
}

#[test]
fn a_failed_upsert_keeps_the_previous_version() {
    let mut e = engine();
    e.upsert_module("m", "pub fn v() -> i64 { 1 }").unwrap();
    let errs = e.upsert_module("m", "pub fn v() -> i64 { 2 ").unwrap_err();
    assert_eq!(errs.len(), 1);
    assert_eq!(errs[0].module, "m");
    assert!(errs[0].message.starts_with("syntax error"), "{}", errs[0]);
    assert_eq!(show(&e, "m", "v"), "1");
}

#[test]
fn the_sandbox_rejects_escapes_with_their_spans() {
    let mut e = HotEngine::with_config(EvalLimits::DEFAULT, CompileConfig::sandboxed());
    let src = r#"pub fn a() -> i64 { unsafe { 1 } }
pub fn b() -> String { std::fs::read_to_string("x").unwrap() }
extern "C" { fn puts(); }
pub fn c(p: *const u8) -> i64 { 0 }
pub fn d() -> &'static str { env!("HOME") }
pub fn e() -> &'static str { include_str!("secret.txt") }
use std::process::Command;
"#;
    let errs = e.upsert_module("m", src).unwrap_err();
    let got: Vec<(u32, &str)> = errs.iter().map(|d| (d.line, d.message.as_str())).collect();
    for (line, what) in [
        (1, "`unsafe`"),
        (2, "std::fs"),
        (3, "`extern`"),
        (4, "raw pointer"),
        (5, "env!"),
        (6, "include_str!"),
        (7, "std::process"),
    ] {
        assert!(
            got.iter().any(|(l, m)| *l == line && m.contains(what)),
            "no `{what}` diagnostic on line {line}: {got:?}"
        );
    }
    assert!(errs.iter().all(|d| d.column > 0 && d.hint.is_some()));
    // Nothing was installed.
    assert!(e.module_id("m").is_none());
    // The same source is accepted (and only fails when run) without the sandbox.
    assert!(engine()
        .upsert_module("m", "pub fn a() -> i64 { unsafe { 1 } }")
        .is_ok());
}

#[test]
fn operands_past_sixteen_bits_use_an_extension_word() {
    let mut e = engine();
    // 70,000 distinct constants: the constant index needs more than 16 bits.
    let mut body = String::from("pub fn big() -> i64 { let mut t = 0;\n");
    for i in 0..70_000 {
        body.push_str(&format!("t += {};\n", i * 2 + 1_000_001));
    }
    body.push_str("t }");
    e.upsert_module("m", &body).unwrap();
    let expect: i64 = (0..70_000i64).map(|i| i * 2 + 1_000_001).sum();
    let limits = EvalLimits {
        max_render_ops: u32::MAX,
        ..EvalLimits::DEFAULT
    };
    e.set_limits(limits);
    assert_eq!(call(&e, "m", "big", vec![]).unwrap(), HotVal::Int(expect));
    let listing = e.disassemble("m", "big").unwrap();
    assert!(listing.contains("bx=69999\n"), "no wide operand");
}

#[test]
fn too_many_arguments_is_a_diagnostic_not_a_truncation() {
    let mut e = engine();
    let args: Vec<String> = (0..300).map(|i| i.to_string()).collect();
    let src = format!(
        "pub fn f() -> i64 {{ g({}) }}\nfn g() -> i64 {{ 0 }}",
        args.join(", ")
    );
    e.upsert_module("m", &src).unwrap();
    let d = fails(&e, "m", "f");
    assert!(
        d.message
            .contains("too many arguments in one call (300, at most 255)"),
        "{d}"
    );
    assert_eq!((d.line, d.col), (1, 21));
}

const TRAPS: &str = r#"
pub fn div0(z: i64) -> i64 { 10 / z }
pub fn rem0(z: i64) -> i64 { 10 % z }
pub fn overflow(n: i64) -> i64 { n * 9223372036854775807 }
pub fn neg(n: i64) -> i64 { -(n - 9223372036854775807 - 1) }
pub fn index(n: i64) -> i64 { let v = vec![1, 2, 3]; v[n as usize] }
pub fn cast(n: i64) -> i64 { let v = vec![n]; v as i64 }
pub fn unwrap(n: i64) -> i64 { let o: Option<i64> = None; o.unwrap() + n }
pub fn unknown(n: i64) -> i64 { hidden(n) }
pub fn fuel(n: i64) -> i64 { let mut i = 0; loop { i += n; } }
pub fn depth(n: i64) -> i64 { depth(n + 1) }
pub fn collection(n: i64) -> usize { (0..n * 100_000_000).collect::<Vec<_>>().len() }
pub fn string(n: i64) -> usize { "ab".repeat((n * 1_000_000_000) as usize).len() }
pub fn heap(n: i64) -> usize { let mut keep = Vec::new(); for i in 0..3000 { keep.push(vec![n; 2000]); } keep.len() }
"#;

#[test]
fn every_trap_is_a_diagnostic_with_its_location() {
    let mut e = engine();
    e.upsert_module("m", TRAPS).unwrap();
    let cases: [(&str, i64, &str); 13] = [
        ("div0", 0, "division by zero"),
        ("rem0", 0, "remainder by zero"),
        ("overflow", 2, "attempt to multiply with overflow"),
        ("neg", 0, "attempt to negate with overflow"),
        ("index", 5, "index 5 out of bounds (len 3)"),
        ("cast", 1, "cannot cast list to `i64`"),
        ("unwrap", 1, "called `Option::unwrap()` on a `None` value"),
        ("unknown", 1, "unknown function `hidden`"),
        ("fuel", 1, "limit exceeded"),
        ("depth", 1, "call depth"),
        ("collection", 1, "limit exceeded"),
        ("string", 1, "limit exceeded"),
        ("heap", 1, "heap"),
    ];
    for (f, arg, msg) in cases {
        let d = call(&e, "m", f, vec![HotVal::Int(arg)]).expect_err(f);
        assert!(d.message.contains(msg), "{f}: {d}");
        let line = TRAPS
            .lines()
            .position(|l| l.contains(&format!("fn {f}(")))
            .unwrap() as u32
            + 1;
        assert_eq!(d.line, line, "{f}: {d}");
        assert!(d.col > 1, "{f}: {d}");
        assert_eq!(d.file.to_str(), Some("m.rs"));
    }
}

#[test]
fn closures_are_values_that_copy() {
    let mut e = engine();
    e.upsert_module(
        "m",
        "pub fn f() -> i64 { let c = || 1; let a = c; let b = c; b() + a() }",
    )
    .unwrap();
    // Closures are cloneable values, so reading one twice is fine. (Moving an element under
    // construction twice is covered by the differential test, which has a UI backend.)
    assert_eq!(show(&e, "m", "f"), "2");
}

#[test]
fn the_heap_limit_is_its_own_error() {
    let mut e = engine();
    e.upsert_module("m", "pub fn f() -> usize { let mut keep = Vec::new(); for i in 0..100 { keep.push(vec![i; 1000]); } keep.len() }")
        .unwrap();
    assert_eq!(show(&e, "m", "f"), "100");
    e.set_limits(EvalLimits {
        max_heap_bytes: 100_000,
        ..EvalLimits::DEFAULT
    });
    let d = fails(&e, "m", "f");
    assert!(d.message.contains("limit exceeded: heap"), "{d}");
    assert!(d.message.contains("at most 100000"), "{d}");
}

#[test]
fn the_disassembler_lists_one_instruction_per_line() {
    let mut e = engine();
    e.upsert_module(
        "m",
        "pub fn sum(xs: Vec<i64>) -> i64 {\n    let mut t = 0;\n    for x in xs {\n        if x > 2 { t += x; }\n    }\n    t\n}",
    )
    .unwrap();
    let listing = e.disassemble("m", "sum").unwrap();
    let expected = include_str!("snapshots/disassemble_sum.txt");
    if std::env::var("UPDATE_SNAPSHOTS").is_ok() {
        std::fs::write(
            concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/tests/snapshots/disassemble_sum.txt"
            ),
            &listing,
        )
        .unwrap();
    } else {
        assert_eq!(listing, expected);
    }
    assert_eq!(
        call(
            &e,
            "m",
            "sum",
            vec![HotVal::list(vec![
                HotVal::Int(1),
                HotVal::Int(3),
                HotVal::Int(5)
            ])]
        )
        .unwrap(),
        HotVal::Int(8)
    );
}

#[test]
fn closures_keep_the_module_version_they_were_made_in() {
    let mut e = engine();
    e.upsert_module("m", "pub fn make() -> impl Fn(i64) -> i64 { let k = 10; move |x| x + k + helper() }\nfn helper() -> i64 { 1 }")
        .unwrap();
    let backend = Data::new();
    let closure = e
        .call(&backend, "m", "make", vec![], None, None, &mut ())
        .unwrap();
    e.upsert_module(
        "m",
        "pub fn make() -> i64 { 0 }\nfn helper() -> i64 { 1000 }",
    )
    .unwrap();
    let RtVal::Closure(c) = closure else {
        panic!("not a closure")
    };
    let mut ctx = Ctx {
        window: None,
        cx: &mut (),
        backend: &backend,
    };
    let v = ctx
        .call_closure(&c, vec![RtVal::Data(HotVal::Int(5))])
        .unwrap();
    assert_eq!(v.as_hot(), Some(&HotVal::Int(16)));
}

#[test]
fn reupserted_items_report_their_new_place_when_lines_above_them_move() {
    let mut e = engine();
    let body = "pub fn boom() -> i64 { let v: Vec<i64> = Vec::new(); v[3] }";
    let src = format!("pub fn one() -> i64 {{ 1 }}\n{body}\n");
    e.upsert_module("m", &src).unwrap();
    let d = fails(&e, "m", "boom");
    assert_eq!((d.line, d.col), (2, 54), "{d}");
    // Three lines and a comment above it, and a second item before it on its own line: the
    // unchanged text of `boom` is reused, its place is not.
    let moved =
        format!("// note\n\n\npub fn one() -> i64 {{ 1 }}\npub fn two() -> i64 {{ 2 }} {body}\n");
    e.upsert_module("m", &moved).unwrap();
    let d = fails(&e, "m", "boom");
    assert_eq!((d.line, d.col), (5, 80), "{d}");
    assert_eq!(show(&e, "m", "two"), "2");
    // A syntax error in a changed item is reported where it is and keeps the last version.
    let errs = e
        .upsert_module("m", &format!("{moved}\npub fn three() -> i64 {{ 3 + }}\n"))
        .unwrap_err();
    assert_eq!((errs[0].line, errs[0].column), (7, 29), "{}", errs[0]);
    assert_eq!(show(&e, "m", "two"), "2");
}
