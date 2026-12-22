//! `&mut` places handed to host calls, on an immediate-mode backend shaped like egui (see
//! `imm`): a host widget writes the guest's place while it runs (`ui.checkbox(&mut s.on, ..)`),
//! or later through a widget it returned (`ui.add(Knob::new(&mut s.v))`), from the function
//! itself or from closures the host runs at once (`ui.group(|ui| ..)`); and the `&mut`
//! parameter of the entry function, passed as a `HotPlace`, holds its final value when the run
//! ends.

#![cfg(feature = "vm")]

mod imm;
use imm::*;

use hot_ui::{EvalLimits, HotEngine, HotPlace, HotVal, RtVal};

const TYPES: &str = r#"
#[derive(Clone, Debug, Default)]
pub struct Item { pub on: bool, pub name: String }

#[derive(Clone, Debug, Default)]
pub struct State { pub on: bool, pub name: String, pub v: f64, pub count: i64, pub items: Vec<Item> }

pub fn init() -> State {
    State {
        on: false,
        name: "a".to_string(),
        v: 1.0,
        count: 0,
        items: vec![Item { on: false, name: "x".to_string() }, Item { on: true, name: "y".to_string() }],
    }
}
"#;

fn engine(body: &str) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module("m", &format!("{TYPES}\n{body}"))
        .expect("upserts");
    e
}

/// Runs `f(ui, state)` with the state of `init()` passed as a place; returns what `f` returned,
/// the state left in the place, and the ui's log.
fn run(e: &HotEngine, f: &str) -> (HotVal, HotVal, Vec<String>) {
    let (out, place, ui) = try_run(e, f);
    match out {
        Ok(v) => (v, place.get(), ui.log),
        Err(d) => panic!("{f} failed: {d}"),
    }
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

fn field<'a>(v: &'a HotVal, path: &str) -> &'a HotVal {
    let mut cur = v;
    for seg in path.split('.') {
        cur = match seg.parse::<usize>() {
            Ok(i) => match cur {
                HotVal::List(items) => &items[i],
                other => panic!("no index {i} in {other:?}"),
            },
            Err(_) => cur
                .field(seg)
                .unwrap_or_else(|| panic!("no field {seg} in {cur:?}")),
        };
    }
    cur
}

#[test]
fn a_host_widget_writes_a_local() {
    let e = engine(
        r#"
pub fn view(ui: &mut Ui, state: &mut State) -> (bool, String) {
    let mut flag = false;
    let changed = ui.checkbox(&mut flag, "flag");
    let mut text = String::from("hi");
    ui.text(&mut text);
    ui.text(&mut text);
    (flag && changed, text)
}
"#,
    );
    let (out, _, log) = run(&e, "view");
    assert_eq!(
        out,
        HotVal::tuple(vec![HotVal::Bool(true), HotVal::str("hi++")])
    );
    assert_eq!(log, vec!["checkbox flag"]);
}

#[test]
fn a_host_widget_writes_a_field_and_a_list_element() {
    let e = engine(
        r#"
pub fn view(ui: &mut Ui, state: &mut State) -> bool {
    ui.checkbox(&mut state.on, "on");
    let i = 1;
    ui.checkbox(&mut state.items[i].on, "item");
    ui.checkbox(&mut state.items[0].on, "item");
    ui.text(&mut state.items[0].name);
    let mut local = init();
    ui.checkbox(&mut local.items[1].on, "local");
    state.on && local.items[1].on == false
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(out, HotVal::Bool(true));
    assert_eq!(field(&state, "on"), &HotVal::Bool(true));
    assert_eq!(field(&state, "items.0.on"), &HotVal::Bool(true));
    assert_eq!(field(&state, "items.1.on"), &HotVal::Bool(false));
    assert_eq!(field(&state, "items.0.name"), &HotVal::str("x+"));
}

#[test]
fn a_field_of_a_mut_parameter_of_a_helper() {
    let e = engine(
        r#"
fn toggle(ui: &mut Ui, s: &mut State) {
    ui.checkbox(&mut s.on, "on");
    ui.text(&mut s.name);
}
pub fn view(ui: &mut Ui, state: &mut State) -> String {
    toggle(ui, state);
    toggle(ui, state);
    toggle(ui, state);
    state.name.clone()
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(out, HotVal::str("a+++"));
    assert_eq!(field(&state, "on"), &HotVal::Bool(true));
    assert_eq!(field(&state, "name"), &HotVal::str("a+++"));
}

#[test]
fn a_widget_made_with_a_place_writes_it_when_it_is_added() {
    let e = engine(
        r#"
pub fn view(ui: &mut Ui, state: &mut State) -> f64 {
    ui.add(Knob::new(&mut state.v).step(2.0));
    let k = Knob::new(&mut state.v).step(0.5);
    ui.label("between");
    ui.add(k);
    let mut local = 10.0;
    let k = Knob::new(&mut local).also(&mut state.count);
    ui.add(k);
    state.v + local
}
"#,
    );
    let (out, state, log) = run(&e, "view");
    assert_eq!(field(&state, "v"), &HotVal::Float(3.5));
    assert_eq!(field(&state, "count"), &HotVal::Int(42));
    assert_eq!(out, HotVal::Float(3.5 + 11.0));
    assert_eq!(log, vec!["between"]);
}

#[test]
fn the_same_inside_a_group() {
    let e = engine(
        r#"
pub fn view(ui: &mut Ui, state: &mut State) -> (i64, bool, f64) {
    let mut flag = false;
    let mut count = 0;
    let i = 1;
    ui.group(|ui| {
        ui.checkbox(&mut flag, "flag");
        ui.checkbox(&mut state.on, "on");
        ui.checkbox(&mut state.items[i].on, "item");
        ui.text(&mut state.name);
        ui.add(Knob::new(&mut state.v).step(2.0));
        let k = Knob::new(&mut state.v);
        ui.add(k);
        count += 1;
        state.count += 1;
    });
    (count, flag, state.v)
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(
        out,
        HotVal::tuple(vec![HotVal::Int(1), HotVal::Bool(true), HotVal::Float(4.0)])
    );
    assert_eq!(field(&state, "on"), &HotVal::Bool(true));
    assert_eq!(field(&state, "items.1.on"), &HotVal::Bool(false));
    assert_eq!(field(&state, "name"), &HotVal::str("a+"));
    assert_eq!(field(&state, "v"), &HotVal::Float(4.0));
    assert_eq!(field(&state, "count"), &HotVal::Int(1));
}

#[test]
fn two_groups_deep() {
    let e = engine(
        r#"
pub fn view(ui: &mut Ui, state: &mut State) -> (i64, bool, f64) {
    let mut flag = false;
    let mut count = 0;
    ui.group(|ui| {
        count += 1;
        ui.group(|ui| {
            ui.checkbox(&mut flag, "flag");
            ui.checkbox(&mut state.items[0].on, "item");
            ui.text(&mut state.name);
            let k = Knob::new(&mut state.v).step(3.0);
            ui.add(k);
            count += 10;
            state.count += 5;
        });
        ui.text(&mut state.name);
        count += 100;
    });
    (count, flag, state.v)
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(
        out,
        HotVal::tuple(vec![
            HotVal::Int(111),
            HotVal::Bool(true),
            HotVal::Float(4.0)
        ])
    );
    assert_eq!(field(&state, "items.0.on"), &HotVal::Bool(true));
    assert_eq!(field(&state, "name"), &HotVal::str("a++"));
    assert_eq!(field(&state, "v"), &HotVal::Float(4.0));
    assert_eq!(field(&state, "count"), &HotVal::Int(5));
}

#[test]
fn a_host_table_function_and_a_temporary() {
    let e = engine(
        r#"
pub fn view(ui: &mut Ui, state: &mut State) -> i64 {
    let mut n = 1;
    bump(&mut n);
    bump(&mut state.count);
    bump(&mut 40);
    let mut many = vec![1, 2];
    bump(&mut many[1]);
    n * 100 + many[1]
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(out, HotVal::Int(203));
    assert_eq!(field(&state, "count"), &HotVal::Int(1));
}

#[test]
fn a_closure_the_host_passes_a_place() {
    let e = engine(
        r#"
pub fn view(ui: &mut Ui, state: &mut State) {
    ui.edit(|v| {
        *v += 4;
        bump(&mut *v);
    });
    let mut seen = 0;
    ui.edit(|v| { seen = *v; *v = 9; });
    ui.label(&format!("seen {seen}"));
}
"#,
    );
    let (_, _, log) = run(&e, "view");
    assert_eq!(log, vec!["edited 6", "edited 9", "seen 1"]);
}

#[test]
fn an_entry_parameter_passed_as_data_works_as_before() {
    let e = engine(
        r#"
pub fn view(ui: &mut Ui, state: &mut State) -> bool {
    ui.checkbox(&mut state.on, "on");
    state.on
}
"#,
    );
    let backend = Imm::new();
    let init = e
        .call(&backend, "m", "init", Vec::new(), None, None, &mut ())
        .unwrap_or_else(|d| panic!("{d}"))
        .into_hot()
        .unwrap_or(HotVal::Unit);
    let mut ui = Ui::default();
    let out = e
        .call(
            &backend,
            "m",
            "view",
            vec![RtVal::Window, RtVal::Data(init)],
            None,
            Some(&mut ui),
            &mut (),
        )
        .unwrap_or_else(|d| panic!("{d}"));
    assert_eq!(out.into_hot().ok(), Some(HotVal::Bool(true)));
}

#[test]
fn a_failed_run_leaves_the_place_as_it_was() {
    let e = engine(
        r#"
pub fn unknown(ui: &mut Ui, state: &mut State) {
    ui.checkbox(&mut state.on, "on");
    state.count = 7;
    ui.no_such_widget();
}
pub fn in_group(ui: &mut Ui, state: &mut State) {
    ui.group(|ui| {
        ui.checkbox(&mut state.on, "on");
        state.count = 7;
        ui.no_such_widget();
    });
}
pub fn spins(ui: &mut Ui, state: &mut State) {
    ui.checkbox(&mut state.on, "on");
    loop { state.count += 1; }
}
"#,
    );
    for f in ["unknown", "in_group", "spins"] {
        let (out, place, _) = try_run(&e, f);
        let d = out.expect_err("the run fails");
        assert!(
            d.message.contains("no_such_widget") || d.message.contains("operations"),
            "{f}: {d}"
        );
        let state = place.get();
        assert_eq!(field(&state, "on"), &HotVal::Bool(false), "{f}");
        assert_eq!(field(&state, "count"), &HotVal::Int(0), "{f}");
    }
}

#[test]
fn a_mut_parameter_passed_on_as_it_is_is_the_same_place() {
    let e = engine(
        r#"
fn flip(ui: &mut Ui, open: &mut bool) {
    ui.checkbox(open, "open");
}
fn edit_name(ui: &mut Ui, name: &mut String) {
    ui.text(name);
    ui.label(name);
}
fn inner(ui: &mut Ui, s: &mut State) {
    edit_name(ui, &mut s.name);
    bump(&mut s.count);
}
fn count(n: &mut i64) {
    bump(n);
    bump(n);
}
pub fn f(ui: &mut Ui, state: &mut State) -> i64 {
    flip(ui, &mut state.on);
    inner(ui, state);
    count(&mut state.count);
    ui.group(|ui| {
        edit_name(ui, &mut state.items[1].name);
        ui.group(|ui| flip(ui, &mut state.items[0].on));
    });
    let mut k = 1;
    count(&mut k);
    k
}
pub fn g(ui: &mut Ui, state: &mut State) {
    ui.text(&mut state.name);
    bump(&mut state.count);
    flip(ui, &mut state.on);
    count(&mut state.count);
}
"#,
    );
    let (out, state, log) = run(&e, "f");
    assert_eq!(out, HotVal::Int(3));
    assert_eq!(field(&state, "on"), &HotVal::Bool(true));
    assert_eq!(field(&state, "name"), &HotVal::str("a+"));
    assert_eq!(field(&state, "count"), &HotVal::Int(3));
    assert_eq!(field(&state, "items.1.name"), &HotVal::str("y+"));
    assert_eq!(field(&state, "items.0.on"), &HotVal::Bool(true));
    assert_eq!(log, vec!["checkbox open", "a+", "y+", "checkbox open"]);
    let (_, state, _) = run(&e, "g");
    assert_eq!(field(&state, "count"), &HotVal::Int(3));
    assert_eq!(field(&state, "name"), &HotVal::str("a+"));
}

#[test]
fn a_closure_parameter_given_a_place_is_passed_on_as_one() {
    let e = engine(
        r#"
pub fn f(ui: &mut Ui, state: &mut State) {
    ui.edit(|v| {
        bump(v);
        bump(v);
    });
    ui.edit(|v: &mut i64| bump(v));
    let add = |n: i64| n + 1;
    state.count = add(state.count);
    let xs = vec![1, 2];
    let ys: Vec<i64> = xs.iter().map(|x| add(*x)).collect();
    state.count += ys[1];
}
"#,
    );
    let (_, state, log) = run(&e, "f");
    assert_eq!(log, vec!["edited 3", "edited 2"]);
    assert_eq!(field(&state, "count"), &HotVal::Int(4));
}

#[test]
fn a_mut_parameter_through_closures_and_helpers_reaches_a_host_widget() {
    let e = engine(
        r#"
fn row(ui: &mut Ui, s: &mut State) { ui.checkbox(&mut s.on, "on"); }
fn rename(ui: &mut Ui, name: &mut String) { ui.text(name); }
fn count(n: &mut i64) { bump(n); }
fn panel(ui: &mut Ui, s: &mut State) {
    ui.group(|ui| row(ui, s));
    ui.group(|ui| ui.group(|ui| rename(ui, &mut s.name)));
    let mut again = || count(&mut s.count);
    again();
    again();
}
pub fn view(ui: &mut Ui, state: &mut State) -> (bool, i64) {
    ui.group(|ui| panel(ui, state));
    (state.on, state.count)
}
"#,
    );
    let (out, state, log) = run(&e, "view");
    assert_eq!(out, HotVal::tuple(vec![HotVal::Bool(true), HotVal::Int(2)]));
    assert_eq!(field(&state, "name"), &HotVal::str("a+"));
    assert_eq!(log, vec!["checkbox on"]);
}

#[test]
fn a_widget_outlives_the_frames_that_built_it() {
    let e = engine(
        r#"
fn knob(v: &mut f64) -> Knob { Knob::new(v).step(2.0) }
fn knob_of(s: &mut State) -> Knob { knob(&mut s.v) }
fn local_knob() -> Knob { let mut gone = 0.0; Knob::new(&mut gone) }
pub fn view(ui: &mut Ui, state: &mut State) -> (f64, f64, f64) {
    ui.add(knob_of(state));
    let mut mine = init();
    let k = knob_of(&mut mine);
    ui.add(k);
    let mut x = 0.5;
    let make = || Knob::new(&mut x);
    let k = make();
    ui.add(k);
    ui.add(local_knob());
    (state.v, mine.v, x)
}
"#,
    );
    let (out, state, _) = run(&e, "view");
    assert_eq!(
        out,
        HotVal::tuple(vec![
            HotVal::Float(3.0),
            HotVal::Float(3.0),
            HotVal::Float(1.5)
        ])
    );
    assert_eq!(field(&state, "v"), &HotVal::Float(3.0));
}

/// A `&mut i64` handed on as it is (Rust reborrows it) is the same place, whatever binds it
/// (a parameter, a `let` alias, a `&mut` loop variable, a pattern binding), wherever it is used
/// (directly, in a closure the host runs, a `move` one, one the run runs in place, two deep),
/// and whatever it is handed to (a host method on `ui`, a host function, a widget constructor
/// added later, an interpreted helper).
#[test]
fn a_mut_reference_handed_on_bare_is_the_place_everywhere() {
    let binders: [(&str, &str); 6] = [
        ("param", "fn body_{k}(ui: &mut Ui, n: &mut i64) { {ctx} }\npub fn f_{k}(ui: &mut Ui, state: &mut State) { body_{k}(ui, &mut state.count); }"),
        ("alias", "pub fn f_{k}(ui: &mut Ui, state: &mut State) { let n = &mut state.count; {ctx} }"),
        ("loop", "pub fn f_{k}(ui: &mut Ui, state: &mut State) { let mut cs = vec![state.count]; for n in cs.iter_mut() { {ctx} } state.count = cs[0]; }"),
        ("pattern", "pub fn f_{k}(ui: &mut Ui, state: &mut State) { let State { count: n, .. } = state; {ctx} }"),
        ("match", "pub fn f_{k}(ui: &mut Ui, state: &mut State) { match &mut state.count { n => { {ctx} } } }"),
        ("closure", "pub fn f_{k}(ui: &mut Ui, state: &mut State) { let mut g = |ui: &mut Ui, n| { {ctx} }; g(ui, &mut state.count); }"),
    ];
    let contexts = [
        ("direct", "{sink}"),
        ("closure", "ui.group(|ui| { {sink} });"),
        ("move", "ui.group(move |ui| { {sink} });"),
        ("in_run", "ui.scope(|ui| { {sink} });"),
        ("deep", "ui.group(|ui| { ui.scope(|ui| { {sink} }); });"),
    ];
    let sinks = [
        ("method", "ui.inc(n);"),
        ("hostfn", "bump(n);"),
        ("node", "let k = Knob::new(n); ui.add(k);"),
        ("helper", "helper(n);"),
    ];
    let mut src = String::from("fn helper(n: &mut i64) { *n += 1; }\n");
    let mut names = Vec::new();
    for (b, btpl) in binders {
        for (c, ctpl) in contexts {
            for (s, stpl) in sinks {
                let k = format!("{b}_{c}_{s}");
                let ctx = ctpl.replace("{sink}", stpl);
                src.push_str(&btpl.replace("{ctx}", &ctx).replace("{k}", &k));
                src.push('\n');
                names.push(k);
            }
        }
    }
    let e = engine(&src);
    let mut bad = Vec::new();
    for k in &names {
        let (out, place, _) = try_run(&e, &format!("f_{k}"));
        match out {
            Ok(_) => {
                let got = place.get();
                if field(&got, "count") != &HotVal::Int(1) {
                    bad.push(format!("{k}: count {:?}", field(&got, "count")));
                }
            }
            Err(d) => bad.push(format!("{k}: {d}")),
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {}:\n{}",
        bad.len(),
        names.len(),
        bad.join("\n")
    );
}

/// A closure parameter declared `&mut`, captured by an inner closure and handed on as it is.
#[test]
fn a_closure_parameter_captured_by_an_inner_closure_is_the_place() {
    let e = engine(
        r#"
pub fn f(ui: &mut Ui, state: &mut State) {
    ui.edit(|v: &mut i64| {
        let mut again = || bump(v);
        again();
        again();
    });
}
"#,
    );
    let (_, _, log) = run(&e, "f");
    assert_eq!(log, vec!["edited 3"]);
}

/// Under a context filter a refused window method reads as absent: it is not a "did you mean"
/// hint, and its refusal names the receiver as the guest wrote it.
#[test]
fn a_refused_window_method_is_no_hint_and_its_refusal_names_the_receiver() {
    let src = format!(
        "{TYPES}\npub fn typo(ui: &mut Ui, state: &mut State) {{ ui.checkbx(&mut state.on, \"x\"); }}\n\
         pub fn direct(ui: &mut Ui, state: &mut State) {{ ui.checkbox(&mut state.on, \"x\"); }}\n\
         pub fn inner(ui: &mut Ui, state: &mut State) {{ ui.group(|w| {{ w.checkbox(&mut state.on, \"x\"); }}); }}"
    );
    let with = |refused: &'static str| {
        let mut e = HotEngine::new(EvalLimits::DEFAULT);
        e.set_context_filter(move |kind, m| !(kind == hot_ui::ContextKind::Window && m == refused));
        e.upsert_module("m", &src).expect("upserts");
        e
    };
    let e = with("checkbox");
    let d = try_run(&e, "typo").0.expect_err("unknown");
    assert!(
        !d.hint.clone().unwrap_or_default().contains("checkbox"),
        "{d:?}"
    );
    let d = try_run(&e, "direct").0.expect_err("refused");
    assert!(d.message.contains("`ui.checkbox()` is not allowed"), "{d}");
    let d = try_run(&e, "inner").0.expect_err("refused");
    assert!(d.message.contains("`w.checkbox()` is not allowed"), "{d}");
    // Allowed, it is the hint.
    let e = with("label");
    let d = try_run(&e, "typo").0.expect_err("unknown");
    assert!(d.hint.unwrap_or_default().contains("checkbox"));
}

/// An untyped closure parameter given a place (`f(&mut x)`, or a place from the host) is that
/// place: written through `*v`, a field, an index, an editing method, and handed on as it is to
/// a host function, a helper, another closure, or captured by an inner one; called by name or
/// as a value. A destructured parameter given a place is a diagnostic.
#[test]
fn an_untyped_closure_parameter_given_a_place_is_the_place() {
    let e = engine(
        r#"
fn helper(n: &mut i64) { *n += 100; }
#[derive(Clone, Debug, Default)]
pub struct P { pub n: i64 }
pub fn f(ui: &mut Ui, state: &mut State) -> String {
    let mut x = 0;
    let deref = |v| *v += 1;
    deref(&mut x);
    let host = |v| bump(v);
    host(&mut x);
    let help = |v| helper(v);
    help(&mut x);
    let on = |v| { let inner = |w| *w += 1000; inner(v); };
    on(&mut x);
    let cap = |v| { let mut h = || bump(v); h(); h(); };
    cap(&mut x);
    let pair = (|v| *v += 10000, 0);
    (pair.0)(&mut x);
    let mut p = P { n: 1 };
    let field = |q| q.n += 1;
    field(&mut p);
    let mut xs = vec![1, 2];
    let index = |v| v[0] = 9;
    index(&mut xs);
    let push = |v| v.push(3);
    push(&mut xs);
    let by_value = |mut v| { v += 1; v };
    let y = 5;
    let z = by_value(y);
    ui.edit(|v| { *v += 5; });
    ui.edit(|v| { let mut h = || bump(v); h(); });
    ui.edit_in_run(|v| { *v += 2; bump(v); });
    let keep = |mut n| { let mut inc = move || { n += 1; n }; inc(); inc() + n * 100 };
    let k = keep(1);
    let say = |t| { let mut g = || ui.label(t); g(); };
    say("hi");
    format!("{x} {} {xs:?} {y} {z} {k}", p.n)
}
pub fn destructured(ui: &mut Ui, state: &mut State) -> i64 {
    let mut t = (1, 2);
    let f = |(a, b)| { *a += 1; };
    f(&mut t);
    t.0
}
"#,
    );
    let (out, _, log) = run(&e, "f");
    assert_eq!(out, HotVal::str("11104 2 [9, 2, 3] 5 6 103"));
    assert_eq!(log, vec!["edited 6", "edited 2", "edited 4", "hi"]);
    let d = try_run(&e, "destructured").0.expect_err("refused");
    assert!(d.message.contains("destructure"), "{d}");
}
