//! Integers in the engine: every literal Rust accepts for its type holds its value, from
//! `i64::MIN` to `u64::MAX`, and arithmetic, comparison, `as` casts, formatting, const folding,
//! the overflow diagnostics and host conversions agree on it. A literal that does not fit its
//! type is a diagnostic at its place, as rustc refuses it.

#![cfg(feature = "vm")]

mod common;
use common::*;

use hot_ui::{EvalLimits, HotEngine, HotVal, HotValue};

fn engine_with(module: &str, src: &str) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module(module, src).expect("upserts");
    e
}

#[test]
fn literals_above_i64_max_hold_their_value_in_every_form() {
    let bin = format!("0b1{}", "0".repeat(63));
    let src = format!(
        "pub fn big() -> u64 {{ 9223372036854775808u64 }}
pub fn max() -> u64 {{ u64::MAX }}
pub fn max_lit() -> u64 {{ 18446744073709551615 }}
pub fn usize_max() -> usize {{ 18_446_744_073_709_551_615usize }}
pub fn usize_max_path() -> usize {{ usize::MAX }}
pub fn hex() -> u64 {{ 0xFFFF_FFFF_FFFF_FFFFu64 }}
pub fn oct() -> u64 {{ 0o1_000_000_000_000_000_000_000u64 }}
pub fn bin() -> u64 {{ {bin} }}
pub fn wide128() -> u128 {{ 9223372036854775808u128 }}
pub fn in_a_let() -> u64 {{ let x = 9223372036854775808u64; x }}
pub fn small_hex() -> i64 {{ 0x7fff_ffff_ffff_ffff }}
"
    );
    let e = engine_with("m", &src);
    assert_eq!(e.compile_all("m").map_err(|d| d[0].to_string()), Ok(11));
    for (f, want) in [
        ("big", "9223372036854775808"),
        ("max", "18446744073709551615"),
        ("max_lit", "18446744073709551615"),
        ("usize_max", "18446744073709551615"),
        ("usize_max_path", "18446744073709551615"),
        ("hex", "18446744073709551615"),
        ("oct", "9223372036854775808"),
        ("bin", "9223372036854775808"),
        ("wide128", "9223372036854775808"),
        ("in_a_let", "9223372036854775808"),
        ("small_hex", "9223372036854775807"),
    ] {
        assert_eq!(show_data(&e, "m", f), want, "{f}");
    }
}

#[test]
fn negative_literals_reach_i64_min() {
    let src = "pub fn lit() -> i64 { -9223372036854775808 }
pub fn suffixed() -> i64 { -9223372036854775808i64 }
pub fn path() -> i64 { i64::MIN }
pub fn arith() -> i64 { -(9223372036854775807) - 1 }
pub const MIN: i64 = -9223372036854775808;
pub fn konst() -> i64 { MIN }
pub fn pattern(n: i64) -> &'static str {
    match n {
        -9223372036854775808 => \"min\",
        -9223372036854775807..=-1 => \"negative\",
        _ => \"other\",
    }
}
pub fn patterns() -> (&'static str, &'static str, &'static str) {
    (pattern(i64::MIN), pattern(-5), pattern(5))
}
pub fn smallest() -> (i8, i16, i32, isize) { (-128i8, -32768i16, -2147483648i32, -9223372036854775808isize) }
";
    let e = engine_with("m", src);
    for f in ["lit", "suffixed", "path", "arith", "konst"] {
        assert_eq!(show_data(&e, "m", f), "-9223372036854775808", "{f}");
    }
    assert_eq!(
        show_data(&e, "m", "patterns"),
        r#"("min", "negative", "other")"#
    );
    assert_eq!(
        show_data(&e, "m", "smallest"),
        "(-128, -32768, -2147483648, -9223372036854775808)"
    );
}

const ARITH: &str = "pub fn big() -> u64 { 9223372036854775808 }
pub fn ops() -> (u64, u64, u64, u64, u64, u64, u64) {
    let b = big();
    (b - 1, b + 1, b / 2, b % 10, b >> 63, b << 1, b | 1)
}
pub fn bits() -> (u64, u64, u64, u64) {
    (u64::MAX & 0xFF, u64::MAX ^ 1, u64::MAX & !0, big() ^ big())
}
pub fn compare() -> (bool, bool, bool, bool, bool, bool) {
    let b = big();
    (b > 1, 9223372036854775807 < b, b == 9223372036854775808, b != u64::MAX, u64::MAX >= b, -1 < b)
}
pub fn sorted() -> Vec<u64> {
    let mut v = vec![u64::MAX, 1, big(), 0];
    v.sort_by_key(|x| *x);
    v
}
pub fn sum() -> u64 { vec![big(), 1, 2].iter().sum() }
pub fn mul() -> u64 { big() * 2 }
pub fn add() -> u64 { u64::MAX + 1 }
pub fn sub() -> u64 { 5 - big() }
pub fn neg() -> i64 { -(big() as i64) }
pub fn sum_overflow() -> u64 { vec![u64::MAX, 1].iter().sum() }
pub fn shift() -> u64 { 1 << big() }
pub fn methods() -> (u64, u64, u64, u64, Option<u64>, Option<u64>) {
    let b = big();
    (b.max(1), b.min(u64::MAX), u64::MAX.wrapping_add(2), u64::MAX.saturating_add(1), b.checked_sub(1), 1u64.checked_sub(b))
}
pub fn abs_min() -> i64 { i64::MIN.abs() }
";

#[test]
fn arithmetic_and_comparison_agree_on_the_value() {
    let e = engine_with("m", ARITH);
    assert_eq!(
        show_data(&e, "m", "ops"),
        "(9223372036854775807, 9223372036854775809, 4611686018427387904, 8, 1, 0, 9223372036854775809)"
    );
    assert_eq!(
        show_data(&e, "m", "bits"),
        "(255, 18446744073709551614, 18446744073709551615, 0)"
    );
    assert_eq!(
        show_data(&e, "m", "compare"),
        "(true, true, true, true, true, true)"
    );
    assert_eq!(
        show_data(&e, "m", "sorted"),
        "[0, 1, 9223372036854775808, 18446744073709551615]"
    );
    assert_eq!(show_data(&e, "m", "sum"), "9223372036854775811");
    assert_eq!(
        show_data(&e, "m", "methods"),
        "(9223372036854775808, 9223372036854775808, 1, 18446744073709551615, Some(9223372036854775807), None)"
    );
}

#[test]
fn overflow_past_the_type_is_a_diagnostic_at_the_operator() {
    let e = engine_with("m", ARITH);
    for (f, needle, msg) in [
        ("mul", "big() * 2", "attempt to multiply with overflow"),
        ("add", "u64::MAX + 1", "attempt to add with overflow"),
        ("sub", "5 - big()", "attempt to subtract with overflow"),
        ("neg", "-(big() as i64)", "attempt to negate with overflow"),
        ("shift", "1 << big()", "attempt to shift left with overflow"),
        (
            "abs_min",
            "i64::MIN.abs()",
            "attempt to negate with overflow",
        ),
        (
            "sum_overflow",
            "vec![u64::MAX, 1]",
            "attempt to add with overflow",
        ),
    ] {
        let d = fails_data(&e, "m", f);
        assert!(d.message.contains(msg), "{f}: {d}");
        let (line, _) = place_of(ARITH, needle);
        assert_eq!(d.line, line, "{f}: {d}");
    }
}

#[test]
fn casts_agree_with_rust() {
    let src = "pub fn big() -> u64 { 9223372036854775808 }
pub fn to_signed() -> (i64, i64, i32, u8, u32, i128) {
    (big() as i64, u64::MAX as i64, u64::MAX as i32, u64::MAX as u8, u64::MAX as u32, big() as i128)
}
pub fn to_unsigned() -> (u64, usize, u64, u128) {
    (-1i64 as u64, -1i64 as usize, i64::MIN as u64, big() as u128)
}
pub fn floats() -> (f64, u64, u64, u64, u64, i64) {
    (big() as f64, 1e19 as u64, -1.0 as u64, 1e30 as u64, (u64::MAX as f64) as u64, 1e30 as i64)
}
pub fn narrow() -> (u8, i8, u16) { (300 as u8, 200 as i8, -1 as u16) }
pub fn negative_u128() -> u128 { -1i64 as u128 }
";
    let e = engine_with("m", src);
    assert_eq!(
        show_data(&e, "m", "to_signed"),
        "(-9223372036854775808, -1, -1, 255, 4294967295, 9223372036854775808)"
    );
    assert_eq!(
        show_data(&e, "m", "to_unsigned"),
        "(18446744073709551615, 18446744073709551615, 9223372036854775808, 9223372036854775808)"
    );
    assert_eq!(
        show_data(&e, "m", "floats"),
        "(9.223372036854776e18, 10000000000000000000, 0, 18446744073709551615, 18446744073709551615, 9223372036854775807)"
    );
    assert_eq!(show_data(&e, "m", "narrow"), "(44, -56, 65535)");
    let d = fails_data(&e, "m", "negative_u128");
    assert!(d.message.contains("u128"), "{d}");
    assert_eq!((d.line, d.col), place_of(src, "-1i64 as u128"));
}

#[test]
fn formatting_prints_the_value() {
    let src = r#"pub fn big() -> u64 { 18446744073709551615 }
pub fn text() -> (String, String, String, String, String) {
    let b = big();
    (format!("{}", b), format!("{b:?}"), b.to_string(), format!("{:>22}", b), format!("{:<4}|", 9223372036854775808u64))
}
"#;
    let e = engine_with("m", src);
    assert_eq!(
        show_data(&e, "m", "text"),
        r#"("18446744073709551615", "18446744073709551615", "18446744073709551615", "  18446744073709551615", "9223372036854775808|")"#
    );
}

#[test]
fn consts_fold_as_the_code_runs() {
    let src = "pub const A: u8 = 300 as u8;
pub const B: u64 = 9223372036854775808 + 1;
pub const C: i8 = -1i64 as i8;
pub const D: u64 = 18446744073709551615 + 1;
pub const E: u64 = u64::MAX - 1;
pub fn folded() -> (u8, u64, i8, u64) { (A, B, C, E) }
pub fn overflow() -> u64 { D }
";
    let e = engine_with("m", src);
    assert_eq!(
        show_data(&e, "m", "folded"),
        "(44, 9223372036854775809, -1, 18446744073709551614)"
    );
    let d = fails_data(&e, "m", "overflow");
    assert!(d.message.contains("overflow"), "{d}");
}

#[test]
fn ranges_and_indexes_take_wide_integers() {
    let src = "pub fn tail() -> Vec<u64> { ((u64::MAX - 2)..=u64::MAX).collect::<Vec<_>>() }
pub fn count() -> u64 { let mut n = 0; for _ in (u64::MAX - 3)..u64::MAX { n += 1; } n }
pub fn index() -> i64 { let v = vec![1, 2, 3]; v[u64::MAX as usize] }
";
    let e = engine_with("m", src);
    assert_eq!(
        show_data(&e, "m", "tail"),
        "[18446744073709551613, 18446744073709551614, 18446744073709551615]"
    );
    assert_eq!(show_data(&e, "m", "count"), "3");
    let d = fails_data(&e, "m", "index");
    assert!(d.message.contains("out of bounds"), "{d}");
}

#[test]
fn literals_that_do_not_fit_their_type_are_diagnostics_at_their_place() {
    let src = "pub fn a() -> u8 { 256u8 }
pub fn b() -> i8 { 128i8 }
pub fn c() -> i8 { -129i8 }
pub fn d() -> i64 { 9223372036854775808i64 }
pub fn e() -> i64 { -9223372036854775809 }
pub fn f() -> u64 { 18446744073709551616u64 }
pub fn g() -> u64 { 18446744073709551616 }
pub fn h() -> i128 { 170141183460469231731687303715884105727i128 }
pub fn i() -> u64 { -5u64 }
pub fn j() -> u128 { u128::MAX }
pub fn k() -> i128 { i128::MIN }
pub fn l() -> u32 { 0x1_0000_0000u32 }
pub fn m() -> f64 { 1e400 }
pub fn n() -> f32 { 3.5e38f32 }
";
    let e = engine_with("m", src);
    let errors = e.compile_all("m").expect_err("every function is refused");
    let cases = [
        ("a", "256u8", "u8"),
        ("b", "128i8", "i8"),
        ("c", "-129i8", "i8"),
        ("d", "9223372036854775808i64", "i64"),
        ("e", "-9223372036854775809", "i64"),
        ("f", "18446744073709551616u64", "u64"),
        ("g", "18446744073709551616 }", "64 bits"),
        (
            "h",
            "170141183460469231731687303715884105727i128",
            "64 bits",
        ),
        ("i", "-5u64", "u64"),
        ("l", "0x1_0000_0000u32", "u32"),
        ("m", "1e400", "f64"),
        ("n", "3.5e38f32", "f32"),
    ];
    for (f, needle, mentions) in cases {
        let d = errors
            .iter()
            .find(|d| d.message.starts_with(&format!("`{f}` cannot run")))
            .unwrap_or_else(|| panic!("no diagnostic for `{f}`: {errors:?}"));
        assert!(d.message.contains(mentions), "{f}: {d}");
        assert_eq!((d.line, d.col), place_of(src, needle), "{f}: {d}");
    }
    // Paths to the bounds of 128-bit types cannot be held either: refused where they are read.
    for (f, needle) in [("j", "u128::MAX"), ("k", "i128::MIN")] {
        let d = fails_data(&e, "m", f);
        assert!(d.message.contains("64 bits"), "{f}: {d}");
        assert_eq!((d.line, d.col), place_of(src, needle), "{f}: {d}");
    }
}

#[test]
fn byte_literals_are_integers() {
    let e = engine_with(
        "m",
        "pub fn byte() -> u8 { b'a' }\npub fn bytes() -> Vec<u8> { let b = b\"hi\"; vec![b[0], b[1]] }",
    );
    assert_eq!(show_data(&e, "m", "byte"), "97");
    assert_eq!(show_data(&e, "m", "bytes"), "[104, 105]");
}

#[test]
fn host_values_cross_with_their_value() {
    let e = engine_with(
        "m",
        "pub fn check(x: u64, y: usize) -> (bool, bool, u64) { (x > 1, y > 1, x - 1) }",
    );
    let out = call_data(
        &e,
        "m",
        "check",
        vec![u64::MAX.to_hot(), usize::MAX.to_hot()],
    )
    .unwrap();
    assert_eq!(format!("{out:?}"), "(true, true, 18446744073709551614)");
    let back = match &out {
        HotVal::Tuple(items) => u64::from_hot(&items[2]),
        other => panic!("{other:?}"),
    };
    assert_eq!(back, Some(u64::MAX - 1));
    // A negative integer is no `u64`, as for every other unsigned type.
    assert_eq!(u64::from_hot(&HotVal::Int(-1)), None);
    assert_eq!(u8::from_hot(&HotVal::Int(-1)), None);
}
