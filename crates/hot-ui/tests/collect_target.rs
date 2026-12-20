//! `.collect()` builds the type that was written for it: its turbofish, the type of the `let` it
//! initializes, or the return type of the function whose value it is. `String` joins the items'
//! text, `Vec<..>` (whatever its items) builds a list, an alias of either is followed, and a
//! target the engine cannot build (`Option<..>`, `Result<..>`, sets, maps, tuples) is a compile
//! error at the call instead of a different value. Any turbofish that mentioned `String`
//! (`collect::<Vec<String>>()`) used to join the items into one string.

#![cfg(feature = "vm")]

mod common;
use common::*;

use hot_ui::{EvalLimits, HotEngine, HotVal};

fn engine(src: &str) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    if let Err(errs) = e.upsert_module("m", src) {
        panic!("the source compiles: {errs:?}\n{src}");
    }
    e
}

fn run(e: &HotEngine, f: &str) -> HotVal {
    e.call(&Data::new(), "m", f, Vec::new(), None, None, &mut ())
        .unwrap_or_else(|d| panic!("{f}: {d}"))
        .into_hot()
        .unwrap_or_else(|_| panic!("{f}: not data"))
}

fn strs(items: &[&str]) -> HotVal {
    HotVal::list(items.iter().copied().map(HotVal::str).collect())
}

const SRC: &str = r#"
type Names = Vec<String>;
type Text = String;
type Rows = Names;
pub fn names() -> Vec<&'static str> { vec!["a", "b"] }
pub fn vec_string() -> Vec<String> { names().into_iter().map(|s| s.to_string()).collect::<Vec<String>>() }
pub fn vec_string_of_list() -> Vec<String> { let v = vec!["a".to_string(), "b".to_string()]; v.iter().cloned().collect::<Vec<String>>() }
pub fn vec_vec_string() -> Vec<Vec<String>> { vec![vec!["a".to_string()], vec!["b".to_string()]].into_iter().collect::<Vec<Vec<String>>>() }
pub fn vec_tuple() -> Vec<(String, i64)> { names().into_iter().map(|s| (s.to_string(), 1)).collect::<Vec<(String, i64)>>() }
pub fn std_vec() -> Vec<String> { names().into_iter().map(|s| s.to_string()).collect::<std::vec::Vec<String>>() }
pub fn string() -> String { names().into_iter().collect::<String>() }
pub fn std_string() -> String { names().into_iter().collect::<std::string::String>() }
pub fn infer() -> Vec<String> { names().into_iter().map(|s| s.to_string()).collect::<Vec<_>>() }
pub fn plain() -> usize { let v: Vec<&str> = names().into_iter().collect(); v.len() }
pub fn let_string() -> String { let s: String = names().into_iter().collect(); s }
pub fn let_vec_string() -> Vec<String> { let v: Vec<String> = names().into_iter().map(|s| s.to_string()).collect(); v }
pub fn let_text() -> String { let s: Text = names().into_iter().collect(); s }
pub fn tail_string() -> String { names().into_iter().collect() }
pub fn tail_vec_string() -> Vec<String> { names().into_iter().map(|s| s.to_string()).collect() }
pub fn alias_names() -> Vec<String> { names().into_iter().map(|s| s.to_string()).collect::<Names>() }
pub fn alias_text() -> String { names().into_iter().collect::<Text>() }
pub fn alias_of_alias() -> Vec<String> { names().into_iter().map(|s| s.to_string()).collect::<Rows>() }
"#;

#[test]
fn collect_builds_the_type_written_for_it() {
    let e = engine(SRC);
    let list = strs(&["a", "b"]);
    let text = HotVal::str("ab");
    let mut wrong = Vec::new();
    for (f, want) in [
        ("vec_string", list.clone()),
        ("vec_string_of_list", list.clone()),
        (
            "vec_vec_string",
            HotVal::list(vec![strs(&["a"]), strs(&["b"])]),
        ),
        (
            "vec_tuple",
            HotVal::list(vec![
                HotVal::tuple(vec![HotVal::str("a"), HotVal::Int(1)]),
                HotVal::tuple(vec![HotVal::str("b"), HotVal::Int(1)]),
            ]),
        ),
        ("std_vec", list.clone()),
        ("string", text.clone()),
        ("std_string", text.clone()),
        ("infer", list.clone()),
        ("plain", HotVal::Int(2)),
        ("let_string", text.clone()),
        ("let_vec_string", list.clone()),
        ("let_text", text.clone()),
        ("tail_string", text.clone()),
        ("tail_vec_string", list.clone()),
        ("alias_names", list.clone()),
        ("alias_text", text.clone()),
        ("alias_of_alias", list.clone()),
    ] {
        let got = run(&e, f);
        if got != want {
            wrong.push(format!("{f}: {got:?}, not {want:?}"));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

/// A target the engine cannot build is refused when the function compiles, at the call's line.
#[test]
fn collect_into_a_type_the_engine_cannot_build_is_a_compile_error() {
    let mut wrong = Vec::new();
    for (what, body) in [
        ("Option<Vec<String>>", "let x = names().into_iter().map(|s| Some(s.to_string())).collect::<Option<Vec<String>>>(); 0"),
        ("Option<String>", "let x = names().into_iter().map(|s| Some(s)).collect::<Option<String>>(); 0"),
        ("Result<Vec<i64>, String>", "let x = vec![1].into_iter().map(|n| Ok(n)).collect::<Result<Vec<i64>, String>>(); 0"),
        ("HashSet<String>", "let x = names().into_iter().map(|s| s.to_string()).collect::<HashSet<String>>(); 0"),
        ("BTreeMap<String, i64>", "let x = names().into_iter().map(|s| (s.to_string(), 1)).collect::<BTreeMap<String, i64>>(); 0"),
        ("(Vec<i64>, Vec<i64>)", "let x = vec![(1, 2)].into_iter().collect::<(Vec<i64>, Vec<i64>)>(); 0"),
        ("Option<String>", "let x: Option<String> = names().into_iter().map(|s| Some(s)).collect(); 0"),
        ("Card", "let x = names().into_iter().collect::<Card>(); 0"),
    ] {
        let src = format!(
            "pub struct Card {{ pub n: i64 }}\n\
             pub fn names() -> Vec<&'static str> {{ vec![\"a\", \"b\"] }}\n\
             pub fn f() -> i64 {{ {body} }}\n"
        );
        // Functions compile when first called, or all at once with `compile_all`: both refuse.
        let e = engine(&src);
        let refused = |errs: &[hot_ui::HotDiagnostic]| {
            errs.iter().any(|d| {
                d.line == 3
                    && d.message.contains("`.collect()` into")
                    && d.message.contains(&what.replace(' ', ""))
            })
        };
        match e.compile_all("m") {
            Err(errs) if refused(&errs) => {}
            other => wrong.push(format!("{what}: compile_all gave {other:?}")),
        }
        match e.call(&Data::new(), "m", "f", Vec::new(), None, None, &mut ()) {
            Err(d) if refused(std::slice::from_ref(&d)) => {}
            Err(d) => wrong.push(format!("{what}: the call failed with {d}")),
            Ok(v) => wrong.push(format!("{what}: ran to {:?}", v.into_hot().ok())),
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
