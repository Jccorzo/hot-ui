//! `&mut` bindings and patterns: `let r = &mut place`, patterns over `&mut place` (and over a
//! variable that is a `&mut` itself), `get_mut`/`first_mut`/`last_mut`/`as_mut`, and
//! `std::mem::{swap, replace, take}` reach the place they name, alone and handed to host calls
//! of the immediate-mode backend of `imm`; the forms that cannot are diagnostics.

#![cfg(feature = "vm")]

mod imm;
use imm::*;

use hot_ui::{EvalLimits, HotEngine, HotPlace, HotVal, RtVal};

const TYPES: &str = r#"
#[derive(Clone, Debug, Default)]
pub struct Item { pub on: bool, pub name: String }

#[derive(Clone, Debug, Default)]
pub enum Mode { #[default] Off, Custom(f64), Named { label: String } }

#[derive(Clone, Debug, Default)]
pub struct State {
    pub on: bool, pub name: String, pub v: f64, pub count: i64,
    pub items: Vec<Item>, pub selected: Option<Item>, pub mode: Mode,
}

#[derive(Clone, Debug, Default)]
pub struct S { pub n: i64, pub xs: Vec<i64> }

pub fn init() -> State {
    State {
        on: false,
        name: "a".to_string(),
        v: 1.0,
        count: 0,
        items: vec![Item { on: false, name: "x".to_string() }, Item { on: true, name: "y".to_string() }],
        selected: Some(Item { on: false, name: "sel".to_string() }),
        mode: Mode::Custom(1.0),
    }
}
"#;

fn engine(body: &str) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module("m", &format!("{TYPES}\n{body}"))
        .expect("upserts");
    e
}

fn try_run(e: &HotEngine, f: &str) -> (Result<HotVal, hot_ui::HotDiagnostic>, HotPlace, Ui) {
    let backend = Imm::new();
    let init = e
        .call(&backend, "m", "init", Vec::new(), None, None, &mut ())
        .expect("init runs")
        .into_hot()
        .unwrap_or(HotVal::Unit);
    let place = HotPlace::new(init);
    let mut ui = Ui::default();
    let out = e
        .call(
            &backend,
            "m",
            f,
            vec![RtVal::Window, RtVal::MutRef(place.clone())],
            None,
            Some(&mut ui),
            &mut (),
        )
        .map(|v| v.into_hot().unwrap_or(HotVal::Unit));
    (out, place, ui)
}

fn run(e: &HotEngine, f: &str) -> (HotVal, HotVal, Vec<String>) {
    let (out, place, ui) = try_run(e, f);
    match out {
        Ok(v) => (v, place.get(), ui.log),
        Err(d) => panic!("{f} failed: {d}"),
    }
}

/// Runs each `pub fn name(ui: &mut Ui, state: &mut State) -> i64` of `body` and compares.
fn ints(body: &str, want: &[(&str, i64)]) {
    let e = engine(body);
    for (f, n) in want {
        let (out, _, _) = run(&e, f);
        assert_eq!(out, HotVal::Int(*n), "{f}");
    }
}

fn field<'a>(v: &'a HotVal, path: &str) -> &'a HotVal {
    let mut cur = v;
    for seg in path.split('.') {
        cur = match seg.parse::<usize>() {
            Ok(i) => match cur {
                HotVal::List(items) => &items[i],
                HotVal::Opt(Some(b)) if i == 0 => b,
                other => panic!("no index {i} in {other:?}"),
            },
            Err(_) => cur
                .field(seg)
                .unwrap_or_else(|| panic!("no field {seg} in {cur:?}")),
        };
    }
    cur
}

fn fails(body: &str, f: &str, needle: &str) {
    let e = engine(body);
    let (out, _, _) = try_run(&e, f);
    match out {
        Err(d) => assert!(d.message.contains(needle), "{f}: {d}"),
        Ok(v) => panic!("{f} returned {v:?} instead of failing with {needle}"),
    }
}

const U: &str = "ui: &mut Ui, state: &mut State";

#[test]
fn the_reported_probes() {
    ints(
        &r#"
pub fn a(U) -> i64 { let mut x = 1; let r = &mut x; *r += 5; x }
pub fn b(U) -> i64 { let mut s = S { n: 1, xs: vec![1] }; let r = &mut s.n; *r += 5; s.n }
pub fn c(U) -> i64 { let mut s = S { n: 1, xs: vec![1] }; let r = &mut s; r.n += 5; r.xs.push(2); s.n + s.xs.len() as i64 }
pub fn e(U) -> i64 { let mut o = Some(1); if let Some(x) = &mut o { *x += 10; } o.unwrap() }
pub fn g(U) -> i64 { let mut s = S { n: 1, xs: vec![1, 2] }; match &mut s { S { n, .. } => { *n += 10; } } s.n }
"#
        .replace("U", U),
        &[("a", 6), ("b", 6), ("c", 8), ("e", 11), ("g", 11)],
    );
}

#[test]
fn a_let_alias_reaches_its_place_every_way() {
    ints(
        &r#"
fn add(n: &mut i64, by: i64) { *n += by; }
pub fn assign(U) -> i64 { let mut v = vec![1, 2, 3]; let mut i = 1; let r = &mut v[i]; i = 0; *r = 20; v[1] + i }
pub fn method(U) -> i64 { let mut v = vec![vec![1]]; let r = &mut v[0]; r.push(2); r.push(3); v[0].len() as i64 }
pub fn helper(U) -> i64 { let mut s = S { n: 1, xs: vec![] }; let r = &mut s.n; add(r, 2); add(&mut *r, 3); s.n }
pub fn chain(U) -> i64 { let mut s = S { n: 1, xs: vec![] }; let r = &mut s; let q = &mut r.n; *q *= 7; s.n }
pub fn read(U) -> i64 { let mut x = 4; let r = &mut x; let y = *r + 1; *r = y * 2; format!("{r}").len() as i64 * 100 + x }
pub fn closure(U) -> i64 { let mut x = 1; let r = &mut x; let mut f = || *r += 1; f(); f(); x }
pub fn moved(U) -> i64 { let mut x = 1; let r = &mut x; let mut f = move || *r += 10; f(); x }
pub fn param(U) -> i64 { let r = &mut state.count; *r = 9; let s = state; s.count += 1; state.count }
pub fn shadow(U) -> i64 { let mut x = 1; let r = &mut x; *r = 2; let r = 50; r + x }
"#
        .replace("U", U),
        &[
            ("assign", 20),
            ("method", 3),
            ("helper", 6),
            ("chain", 7),
            ("read", 210),
            ("closure", 3),
            ("moved", 11),
            ("param", 10),
            ("shadow", 52),
        ],
    );
}

#[test]
fn patterns_over_a_mut_place_bind_its_parts() {
    ints(
        &r#"
fn bump(o: &mut Option<i64>) { if let Some(x) = o { *x += 1; } }
pub fn tuple(U) -> i64 { let mut t = (1, S { n: 2, xs: vec![] }); let (a, b) = &mut t; *a += 10; b.n += 20; t.0 + t.1.n }
pub fn variant(U) -> i64 { match &mut state.mode { Mode::Custom(v) => { *v += 2.0; } _ => {} } match state.mode { Mode::Custom(v) => v as i64, _ => 0 } }
pub fn named(U) -> i64 { state.mode = Mode::Named { label: String::from("a") }; if let Mode::Named { label } = &mut state.mode { label.push_str("bc"); } match &state.mode { Mode::Named { label } => label.len() as i64, _ => 0 } }
pub fn nested(U) -> i64 { let mut o = Some((1, Some(2))); if let Some((a, Some(b))) = &mut o { *a = 5; *b = 6; } let (a, b) = o.unwrap(); a * 10 + b.unwrap() }
pub fn param(U) -> i64 { let mut o = Some(1); bump(&mut o); bump(&mut o); o.unwrap() }
pub fn alias(U) -> i64 { let r = &mut state.selected; if let Some(sel) = r { sel.name.push('!'); } state.selected.clone().unwrap().name.len() as i64 }
pub fn or(U) -> i64 { let mut v = vec![Some(1), None, Some(3)]; for o in v.iter_mut() { match o { Some(x) if *x > 1 => *x *= 10, Some(x) => *x = 0, None => {} } } v[0].unwrap() + v[2].unwrap() }
pub fn while_let(U) -> i64 { let mut s = S { n: 0, xs: vec![] }; let mut o = Some(3); while let Some(x) = &mut o { if *x == 0 { o = None; } else { *x -= 1; s.n += 1; } } s.n }
pub fn let_else(U) -> i64 { let mut o = Some(4); let Some(x) = &mut o else { return 0; }; *x += 1; o.unwrap() }
pub fn ref_mut(U) -> i64 { let mut o = Some(4); if let Some(ref mut x) = o { *x += 1; } match state.mode { Mode::Custom(ref mut v) => *v = 9.0, _ => {} } o.unwrap() * 100 + match state.mode { Mode::Custom(v) => v as i64, _ => 0 } }
pub fn by_value(U) -> i64 { let mut o = Some(4); if let Some(mut x) = o { x += 1; let _ = x; } match &state.mode { Mode::Custom(v) => { let _ = v; } _ => {} } o.unwrap() }
pub fn slice(U) -> i64 { let mut v = vec![1, 2, 3]; if let [a, .., z] = &mut v[..] { *a = 10; *z = 30; } match &mut v { [x, ..] => *x += 1, } v[0] + v[2] }
"#
        .replace("U", U),
        &[
            ("tuple", 33),
            ("variant", 3),
            ("named", 3),
            ("nested", 56),
            ("param", 3),
            ("alias", 4),
            ("or", 30),
            ("while_let", 3),
            ("let_else", 5),
            ("ref_mut", 509),
            ("by_value", 4),
            ("slice", 41),
        ],
    );
}

#[test]
fn element_and_option_accessors_alias() {
    ints(
        &r#"
pub fn get(U) -> i64 { let mut xs = vec![1, 2]; if let Some(x) = xs.get_mut(1) { *x += 40; } if let Some(x) = xs.get_mut(5) { *x = 0; } xs[1] }
pub fn ends(U) -> i64 { let mut xs = vec![1, 2, 3]; if let Some(f) = xs.first_mut() { *f = 7; } if let Some(l) = xs.last_mut() { *l = 9; } let mut e: Vec<i64> = vec![]; if let Some(l) = e.last_mut() { *l = 1; } xs[0] * 10 + xs[2] }
pub fn opt(U) -> i64 { let mut o = Some(5); if let Some(x) = o.as_mut() { *x *= 2; } match state.selected.as_mut() { Some(s) => s.name.push('?'), None => {} } o.unwrap() + state.selected.clone().unwrap().name.len() as i64 }
pub fn unwrap(U) -> i64 { let mut xs = vec![1, 2]; let x = xs.get_mut(0).unwrap(); *x = 5; let o = state.selected.as_mut().expect("some"); o.on = true; *xs.last_mut().unwrap() += 1; xs[0] * 10 + xs[1] + if state.selected.clone().unwrap().on { 100 } else { 0 } }
"#
        .replace("U", U),
        &[("get", 42), ("ends", 79), ("opt", 14), ("unwrap", 153)],
    );
    fails(
        &format!("pub fn f({U}) -> i64 {{ let mut xs = vec![1]; let x = xs.get_mut(3).unwrap(); *x = 1; 0 }}"),
        "f",
        "unwrap",
    );
}

#[test]
fn host_widgets_write_through_aliases_and_pattern_bindings() {
    let e = engine(&format!(
        r#"
pub fn view({U}) {{
    let r = &mut state.name;
    ui.text(r);
    if let Some(sel) = &mut state.selected {{ ui.text(&mut sel.name); ui.checkbox(&mut sel.on, "sel"); }}
    let i = 1;
    if let Some(row) = state.items.get_mut(i) {{ ui.checkbox(&mut row.on, "row"); }}
    match &mut state.mode {{ Mode::Custom(v) => {{ ui.add(Knob::new(v)); }} _ => {{}} }}
    ui.group(|ui| {{
        if let Some(row) = state.items.first_mut() {{ ui.text(&mut row.name); }}
        let c = &mut state.count;
        ui.group(|ui| bump(c));
    }});
}}
"#
    ));
    let (_, state, log) = run(&e, "view");
    assert_eq!(field(&state, "name"), &HotVal::str("a+"));
    assert_eq!(field(&state, "selected.0.name"), &HotVal::str("sel+"));
    assert_eq!(field(&state, "selected.0.on"), &HotVal::Bool(true));
    assert_eq!(field(&state, "items.1.on"), &HotVal::Bool(false));
    assert_eq!(field(&state, "items.0.name"), &HotVal::str("x+"));
    assert_eq!(field(&state, "count"), &HotVal::Int(1));
    let mode = field(&state, "mode");
    assert_eq!(mode.field("0"), Some(&HotVal::Float(2.0)), "{mode:?}");
    assert_eq!(log, vec!["checkbox sel", "checkbox row"]);
}

#[test]
fn mem_swap_replace_and_take() {
    ints(
        &r#"
pub fn swap(U) -> i64 { let mut a = 1; let mut b = 2; std::mem::swap(&mut a, &mut b); a * 10 + b }
pub fn fields(U) -> i64 { let mut s = S { n: 1, xs: vec![5] }; let old = std::mem::replace(&mut s.n, 7); let xs = std::mem::take(&mut s.xs); old * 100 + s.n * 10 + xs.len() as i64 + s.xs.len() as i64 }
pub fn places(U) -> i64 { let mut v = vec![1, 2, 3]; std::mem::swap(&mut v[0], &mut v[2]); let r = &mut v[1]; let t = std::mem::take(r); v[0] * 100 + v[2] * 10 + v[1] + t * 1000 }
pub fn state(U) -> i64 { let name = std::mem::take(&mut state.name); let sel = std::mem::take(&mut state.selected); let item = std::mem::take(&mut state.items[0]); name.len() as i64 + if sel.is_some() { 10 } else { 0 } + item.name.len() as i64 * 100 + state.items[0].name.len() as i64 }
"#
        .replace("U", U),
        &[("swap", 21), ("fields", 171), ("places", 2310), ("state", 111)],
    );
}

#[test]
fn mut_forms_that_cannot_reach_their_place_are_diagnostics() {
    for (src, needle) in [
        (
            "fn pick(s: &mut S) -> &mut i64 { &mut s.n } pub fn f(U) -> i64 { let mut s = S::default(); let n = pick(&mut s); s.n }",
            "returns a `&mut`",
        ),
        (
            "fn pick(s: &mut S) -> &mut i64 { &mut s.n } pub fn f(U) -> i64 { let mut s = S::default(); *pick(&mut s) += 1; s.n }",
            "unsupported assignment target",
        ),
        (
            "pub fn f(U) -> i64 { let mut a = 1; let t = (&mut a, 2); *t.0 += 1; a }",
            "`&mut` reference",
        ),
        (
            "pub fn f(U) -> i64 { let mut a = 1; let s = Some(&mut a); a }",
            "`&mut` reference",
        ),
        (
            "pub fn f(U) -> i64 { let mut a = 1; let mut b = 2; let mut r = &mut a; r = &mut b; *r += 1; a + b }",
            "reassign",
        ),
        (
            "pub fn f(U) -> i64 { let mut xs = vec![1]; let o = xs.get_mut(0); 0 }",
            "`.get_mut()`",
        ),
        (
            "pub fn f(U) -> i64 { let mut xs = vec![1]; xs.iter_mut().nth(0).map(|x| *x = 2); xs[0] }",
            "`.iter_mut()`",
        ),
    ] {
        fails(&src.replace("U", U), "f", needle);
    }
}

#[test]
fn more_mut_forms_reach_their_place() {
    ints(
        &r#"
impl S { fn inc(&mut self) { self.n += 1; } }
pub fn cl(U) -> i64 { let mut x = 1; let mut f = |v: &mut i64| *v += 1; f(&mut x); f(&mut x); x }
pub fn cl_match(U) -> i64 { let mut o = Some(1); let f = |o: &mut Option<i64>| { if let Some(x) = o { *x += 5; } }; f(&mut o); o.unwrap() }
pub fn method(U) -> i64 { let mut s = S::default(); let r = &mut s; r.inc(); r.inc(); s.n }
pub fn each(U) -> i64 { let mut v = vec![1, 2]; let r = &mut v; for x in r { *x += 1; } v[0] + v[1] }
pub fn stack(U) -> i64 { let mut v = vec![1, 2, 3]; while let Some(x) = v.last_mut() { if *x > 10 { break; } *x *= 100; } v[2] }
pub fn host_cl(U) -> i64 { let mut n = 0; ui.edit(|v: &mut i64| { *v += 10; }); n += 1; n }
"#
        .replace("U", U),
        &[("cl", 3), ("cl_match", 6), ("method", 2), ("each", 5), ("stack", 300), ("host_cl", 1)],
    );
}

#[test]
fn a_closure_value_writes_its_mut_parameters_back() {
    ints(
        &r#"
fn make() -> impl Fn(&mut i64) { |v: &mut i64| *v += 100 }
pub fn list(U) -> i64 { let mut x = 1; let fs = vec![|v: &mut i64| *v += 1]; (fs[0])(&mut x); (fs[0])(&mut x); x }
pub fn made(U) -> i64 { let mut s = S::default(); make()(&mut s.n); let mut y = 0; let r = &mut y; make()(r); s.n + y }
"#
        .replace("U", U),
        &[("list", 3), ("made", 200)],
    );
}

#[test]
fn guest_code_cannot_read_an_option_as_a_tuple() {
    fails(
        &format!("pub fn f({U}) -> i64 {{ let o = Some(1); o.0 }}"),
        "f",
        "unknown field `.0`",
    );
}
