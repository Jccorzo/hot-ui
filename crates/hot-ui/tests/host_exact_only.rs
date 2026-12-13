//! Host items registered with `register_fn_exact` and `register_const_exact` answer only the
//! exact path they were registered at (after `use` and aliases are followed), never a shorter,
//! longer or differently qualified spelling, nor a one-segment alias.

#![cfg(feature = "vm")]

mod common;
use common::*;

use hot_ui::{EvalLimits, HotEngine, HotVal, RtVal};

fn host() -> Data {
    Data::with_host(|t| {
        t.register_fn_exact(
            "caps::Vault::new",
            |_: Vec<RtVal<Data>>, _: &mut hot_ui::Ctx<'_, Data>| {
                Ok(RtVal::Data(HotVal::str("capability")))
            },
        );
        t.register_const_exact("caps::TOKEN", HotVal::str("secret"));
    })
}

fn run(src: &str, f: &str) -> String {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module("page", src).expect("upserts");
    call_on(&e, &host(), "page", f)
}

#[test]
fn an_exact_only_function_answers_its_own_path_and_nothing_else() {
    let src = r#"
use caps::Vault;
use caps::Vault as H;
pub fn exact() -> String { caps::Vault::new() }
pub fn imported() -> String { Vault::new() }
pub fn renamed() -> String { H::new() }
pub fn longer() -> String { app::caps::Vault::new() }
pub fn bare() -> String { new() }
"#;
    for f in ["exact", "imported", "renamed"] {
        assert_eq!(run(src, f), "\"capability\"", "{f}");
    }
    for f in ["longer", "bare"] {
        let out = run(src, f);
        assert!(
            !out.contains("capability") && out.contains("unknown function"),
            "{f}: {out}"
        );
    }
    let out = run("pub fn f() -> String { Vault::new() }", "f");
    assert!(!out.contains("\"capability\""), "{out}");
    // An exact-only item is not offered as a near miss either.
    assert!(!out.contains("caps::Vault"), "{out}");
}

#[test]
fn an_exact_only_const_answers_its_own_path_and_nothing_else() {
    let src = r#"
pub fn exact() -> String { caps::TOKEN }
pub fn bare() -> String { TOKEN }
pub fn longer() -> String { app::caps::TOKEN }
"#;
    assert_eq!(run(src, "exact"), "\"secret\"");
    for f in ["bare", "longer"] {
        assert!(!run(src, f).contains("secret"), "{f}");
    }
}
