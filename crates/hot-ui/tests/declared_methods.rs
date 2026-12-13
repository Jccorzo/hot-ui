//! Methods declared in interpreted code on a declared type win over the built-in methods of
//! the same name, as inherent methods do in Rust.

#![cfg(feature = "vm")]

use std::rc::Rc;

use hot_ui::{
    Ctx, EvalLimits, HostTable, HotDiagnostic, HotEngine, HotVal, LocalStateHandle, RtVal,
    UiBackend,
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

fn show(e: &HotEngine, module: &str, f: &str) -> String {
    match e.call(&Data::new(), module, f, Vec::new(), None, None, &mut ()) {
        Ok(v) => format!("{:?}", v.into_hot().unwrap_or(HotVal::Unit)),
        Err(d) => format!("error: {d}"),
    }
}

const METER: &str = r#"
#[derive(Clone, Debug)]
pub struct Meter { pub v: i64 }

pub enum Level { Low, High }

pub struct Pair(pub i64, pub i64);

impl Pair {
    pub fn sum(&self) -> i64 { self.0 + self.1 }
    pub fn clone(&self) -> Pair { Pair(self.1, self.0) }
}

impl Meter {
    fn clone(&self) -> Meter { Meter { v: self.v + 1 } }
    pub fn to_string(&self) -> String { format!("meter {}", self.v) }
    pub fn len(&self) -> i64 { self.v * 10 }
    pub fn is_empty(&self) -> bool { self.v == 99 }
    pub fn eq(&self, other: &Meter) -> bool { self.v + other.v == 3 }
    pub fn into(self) -> i64 { self.v + 100 }
    pub fn iter(&self) -> Vec<i64> { vec![self.v; 2] }
    pub fn map(&self, k: i64) -> i64 { self.v * k }
    pub fn unwrap(&self) -> i64 { -self.v }
    pub fn get(&self, i: i64) -> i64 { self.v + i }
    pub fn push(&mut self, n: i64) { self.v = self.v * 1000 + n; }
    pub fn bump(&mut self) { self.v += 5; }
    pub fn default() -> Meter { Meter { v: 42 } }
    pub fn from(n: i64) -> Meter { Meter { v: n * 2 } }
    pub fn new() -> Meter { Meter { v: 9 } }
}

impl Level {
    fn clone(&self) -> Level { Level::High }
    pub fn to_string(&self) -> String { "level".to_string() }
}

pub fn chained_clone() -> i64 { let m = Meter { v: 1 }; m.clone().clone().v }
pub fn local_clone() -> i64 { let m = Meter { v: 1 }; let c = m.clone(); c.v }
pub fn to_string() -> String { let m = Meter { v: 2 }; m.to_string() }
pub fn len_and_empty() -> (i64, bool) { let m = Meter { v: 3 }; (m.len(), m.is_empty()) }
pub fn eq() -> bool { let a = Meter { v: 1 }; let b = Meter { v: 2 }; a.eq(&b) }
pub fn into() -> i64 { let m = Meter { v: 4 }; m.into() }
pub fn iter() -> Vec<i64> { let m = Meter { v: 5 }; m.iter() }
pub fn map_unwrap_get() -> (i64, i64, i64) { let m = Meter { v: 6 }; (m.map(2), m.unwrap(), m.get(1)) }
pub fn push() -> i64 { let mut m = Meter { v: 7 }; m.push(8); m.v }
pub fn bumped() -> i64 { let mut m = Meter { v: 1 }; m.bump(); m.bump(); m.v }
pub fn assoc() -> (i64, i64, i64) { (Meter::default().v, Meter::from(4).v, Meter::new().v) }
pub fn tuple_struct() -> (i64, i64) { let p = Pair(1, 2); let q = p.clone(); (p.sum(), q.0) }
pub struct Gauge { pub m: Meter }
pub fn bump_a_field() -> i64 { let mut g = Gauge { m: Meter { v: 1 } }; g.m.bump(); g.m.v }
pub fn on_enum() -> (bool, String) {
    let l = Level::Low;
    (matches!(l.clone(), Level::High), l.to_string())
}
pub fn plain_values_keep_the_built_ins() -> (String, i64, bool) {
    let s = "ab".to_string();
    let v = vec![1, 2, 3];
    (s.clone(), v.clone().len() as i64, v.is_empty())
}
"#;

#[test]
fn a_declared_method_wins_over_the_built_in_of_the_same_name() {
    let mut e = engine();
    e.upsert_module("m", METER).expect("compiles");
    let cases = [
        ("chained_clone", "3"),
        ("local_clone", "2"),
        ("to_string", r#""meter 2""#),
        ("len_and_empty", "(30, false)"),
        ("eq", "true"),
        ("into", "104"),
        ("iter", "[5, 5]"),
        ("map_unwrap_get", "(12, -6, 7)"),
        ("push", "7008"),
        ("bumped", "11"),
        ("assoc", "(42, 8, 9)"),
        ("tuple_struct", "(3, 2)"),
        (
            "bump_a_field",
            "error: m.rs:50:73: `Meter::bump` takes `&mut self`: call it on a local variable, so \
             the change is kept",
        ),
        ("on_enum", r#"(true, "level")"#),
        ("plain_values_keep_the_built_ins", r#"("ab", 3, false)"#),
    ];
    let wrong: Vec<String> = cases
        .iter()
        .filter_map(|(f, want)| {
            let got = show(&e, "m", f);
            (got != *want).then(|| format!("{f}: got {got}, want {want}"))
        })
        .collect();
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
