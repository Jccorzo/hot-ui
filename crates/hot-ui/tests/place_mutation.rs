//! The built-in methods that change their receiver (`push`, `pop`, `extend`, `push_str`,
//! `retain`, `sort_by_key`) called on a place: a local, a field of a local, a nested
//! field, an element of a list, a field of `self` in a `&mut self` or `mut self` method, and a
//! place behind a `&mut` parameter. The change is written back to the place, as Rust does; a
//! call that cannot change its place is a diagnostic at the call, never a change that is lost.

#![cfg(feature = "vm")]

mod common;
use common::*;

use hot_ui::{EvalLimits, HotEngine};

fn engine_with(modules: &[(&str, &str)]) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    for (name, src) in modules {
        e.upsert_module(name, src).expect("upserts");
    }
    e
}

const TYPES: &str = r#"
#[derive(Clone, Debug, Default)]
pub struct Line { pub sku: String, pub tags: Vec<String> }

#[derive(Clone, Debug, Default)]
pub struct Order { pub id: i64, pub lines: Vec<Line>, pub notes: Vec<i64>, pub memo: String }

#[derive(Clone, Debug, Default)]
pub struct Book { pub order: Order, pub totals: Vec<i64> }

#[derive(Clone, Debug, Default)]
pub struct Acc { pub total: i64, pub seen: Vec<i64> }
"#;

#[test]
fn a_field_of_a_local_is_changed_in_place() {
    let src = format!(
        "{TYPES}
pub fn acc() -> (i64, Vec<i64>) {{
    let mut acc = Acc {{ total: 0, seen: Vec::new() }};
    for i in 1..=4 {{ acc.total += i; acc.seen.push(i); }}
    (acc.total, acc.seen)
}}
pub fn every_method() -> Vec<i64> {{
    let mut o = Order::default();
    o.notes.push(5);
    o.notes.extend(vec![3, 9, 1, 7, 3]);
    o.notes.retain(|x| *x != 9);
    o.notes.sort_by_key(|x| *x);
    let last = o.notes.pop();
    o.notes.push(last.unwrap_or(0) * 10);
    o.notes
}}
pub fn strings() -> String {{
    let mut o = Order::default();
    o.memo.push_str(\"ab\");
    o.memo.push('c');
    let c = o.memo.pop();
    o.memo.push(c.unwrap_or('?'));
    o.memo.push('!');
    o.memo
}}
"
    );
    let e = engine_with(&[("m", &src)]);
    assert_eq!(show_data(&e, "m", "acc"), "(10, [1, 2, 3, 4])");
    assert_eq!(show_data(&e, "m", "every_method"), "[1, 3, 3, 5, 70]");
    assert_eq!(show_data(&e, "m", "strings"), "\"abc!\"");
}

#[test]
fn nested_fields_and_list_elements_are_changed_in_place() {
    let src = format!(
        "{TYPES}
pub fn nested() -> Vec<String> {{
    let mut b = Book::default();
    b.order.lines.push(Line {{ sku: \"a\".to_string(), tags: Vec::new() }});
    b.order.lines[0].tags.push(\"x\".to_string());
    b.order.lines[0].tags.push(\"y\".to_string());
    b.order.lines[0].sku.push_str(\"-1\");
    let mut out = b.order.lines[0].tags.clone();
    out.push(b.order.lines[0].sku.clone());
    out
}}
pub fn grid() -> Vec<Vec<i64>> {{
    let mut rows = vec![vec![1], vec![2]];
    let i = 1;
    rows[i].push(3);
    rows[i - 1].extend(vec![4, 5]);
    rows[0].retain(|x| *x != 4);
    rows
}}
pub fn arguments_read_the_place_first() -> Vec<i64> {{
    let mut o = Order::default();
    o.notes.push(o.notes.len() as i64);
    o.notes.push(o.notes.len() as i64);
    o.notes.push(o.notes[1] + 10);
    o.notes
}}
"
    );
    let e = engine_with(&[("m", &src)]);
    assert_eq!(show_data(&e, "m", "nested"), "[\"x\", \"y\", \"a-1\"]");
    assert_eq!(show_data(&e, "m", "grid"), "[[1, 5], [2, 3]]");
    assert_eq!(
        show_data(&e, "m", "arguments_read_the_place_first"),
        "[0, 1, 11]"
    );
}

#[test]
fn methods_change_fields_of_self_and_of_mut_parameters() {
    let src = format!(
        "{TYPES}
impl Order {{
    pub fn new(id: i64) -> Order {{ Order {{ id, ..Default::default() }} }}
    pub fn note(&mut self, n: i64) {{ self.notes.push(n); }}
    pub fn tag_first(&mut self, t: &str) {{ self.lines[0].tags.push(t.to_string()); }}
    pub fn with_note(mut self, n: i64) -> Order {{ self.notes.push(n); self }}
}}
fn add_note(o: &mut Order, n: i64) {{ o.notes.push(n); }}
fn add_deref(o: &mut Order, n: i64) {{ (*o).notes.push(n); }}
fn add_all(v: &mut Vec<i64>) {{ v.push(1); v.push(2); }}
fn add_to_book(b: &mut Book) {{ b.order.notes.push(8); b.totals.push(9); }}
pub fn by_ref_self() -> Vec<i64> {{ let mut o = Order::new(1); o.note(1); o.note(2); o.notes }}
pub fn by_value_self() -> Vec<i64> {{ Order::new(1).with_note(3).with_note(4).notes }}
pub fn nested_self() -> Vec<String> {{
    let mut o = Order::new(1);
    o.lines.push(Line::default());
    o.tag_first(\"t\");
    o.lines[0].tags.clone()
}}
pub fn mut_params() -> (Vec<i64>, Vec<i64>, Vec<i64>, Vec<i64>) {{
    let mut o = Order::new(1);
    add_note(&mut o, 5);
    add_deref(&mut o, 6);
    let mut b = Book::default();
    add_to_book(&mut b);
    add_all(&mut b.totals);
    (o.notes, b.order.notes, b.totals.clone(), b.order.notes.clone())
}}
"
    );
    let e = engine_with(&[("m", &src)]);
    assert_eq!(show_data(&e, "m", "by_ref_self"), "[1, 2]");
    assert_eq!(show_data(&e, "m", "by_value_self"), "[3, 4]");
    assert_eq!(show_data(&e, "m", "nested_self"), "[\"t\"]");
    assert_eq!(
        show_data(&e, "m", "mut_params"),
        "([5, 6], [8], [9, 1, 2], [8])"
    );
}

#[test]
fn methods_the_engine_does_not_run_stay_diagnostics_on_a_place() {
    // The methods the engine runs on a list or string in place are `push`, `pop`, `extend`,
    // `push_str`, `retain`, `sort_by_key`, `remove`, `insert`, `clear`, `truncate`, `swap`,
    // `drain`, `dedup`, `sort`, `sort_by`, `reverse` and `insert_str`; any other is refused at
    // the call, on a field as on a local.
    let src = format!(
        "{TYPES}
pub fn insert() -> i64 {{ let mut o = Order::default(); o.notes.resize(2, 0); 0 }}
pub fn remove() -> i64 {{ let mut o = Order::default(); o.notes.split_off(0); 0 }}
pub fn clear() -> i64 {{ let mut o = Order::default(); o.memo.make_ascii_uppercase(); 0 }}
pub fn truncate() -> i64 {{ let mut b = Book::default(); b.order.notes.rotate_left(1); 0 }}
pub fn sort() -> i64 {{ let mut rows = vec![vec![2, 1]]; rows[0].sort_unstable(); 0 }}
pub fn sort_local() -> i64 {{ let mut v = vec![2, 1]; v.sort_unstable(); 0 }}
"
    );
    let e = engine_with(&[("m", &src)]);
    for (f, needle, method) in [
        ("insert", "o.notes.resize(2, 0)", "resize"),
        ("remove", "o.notes.split_off(0)", "split_off"),
        (
            "clear",
            "o.memo.make_ascii_uppercase()",
            "make_ascii_uppercase",
        ),
        ("truncate", "b.order.notes.rotate_left(1)", "rotate_left"),
        ("sort", "rows[0].sort_unstable()", "sort_unstable"),
        ("sort_local", "v.sort_unstable()", "sort_unstable"),
    ] {
        let d = fails_data(&e, "m", f);
        assert_eq!((d.line, d.col), place_of(&src, needle), "{f}: {d}");
        assert!(
            d.message.contains(&format!("unknown method `.{method}()`")),
            "{f}: {d}"
        );
    }
}

#[test]
fn a_builder_that_pushes_onto_a_field_of_self_across_modules() {
    // A `mut self` builder in one module, used through `use` from another.
    let lib = r#"
pub enum Block { Heading { level: u8, text: String }, Table(Table) }
pub struct Table { pub rows: Vec<String> }
impl Table {
    pub fn new() -> Table { Table { rows: Vec::new() } }
    pub fn into_block(self) -> Block { Block::Table(self) }
}
impl Block {
    pub fn heading(level: u8, text: String) -> Block { Block::Heading { level, text } }
    pub fn into_block(self) -> Block { self }
}
pub struct Report { pub title: Option<String>, pub blocks: Vec<Block> }
impl Report {
    pub fn new() -> Report { Report { title: None, blocks: Vec::new() } }
    pub fn title(mut self, t: String) -> Report { self.title = Some(t.into()); self }
    pub fn block(mut self, b: Block) -> Report { self.blocks.push(b.into_block()); self }
}
"#;
    let user = r#"
use report::{Block, Report, Table};
pub fn page() -> usize {
    let r = Report::new()
        .title("x".to_string())
        .block(Block::heading(1, "h".to_string()))
        .block(Table::new().into_block());
    r.blocks.len()
}
pub fn kinds() -> String {
    let r = Report::new().block(Table::new().into_block());
    match &r.blocks[0] { Block::Table(_) => "table".to_string(), _ => "other".to_string() }
}
"#;
    let e = engine_with(&[("report", lib), ("user", user)]);
    assert_eq!(show_data(&e, "user", "page"), "2");
    assert_eq!(show_data(&e, "user", "kinds"), "\"table\"");
}

#[test]
fn a_place_that_cannot_change_is_a_diagnostic_at_the_call() {
    let src = format!(
        "{TYPES}
fn make() -> Order {{ Order::default() }}
pub fn out_of_bounds() -> i64 {{
    let mut rows = vec![vec![1]];
    rows[3].push(2);
    0
}}
pub fn no_such_field() -> i64 {{
    let mut o = Order::default();
    o.missing.push(2);
    0
}}
pub fn not_a_list() -> i64 {{
    let mut o = Order::default();
    o.id.push(2);
    0
}}
pub fn unsupported() -> i64 {{
    let mut o = Order::default();
    o.notes.drain(0..1);
    0
}}
pub fn temporary() -> i64 {{
    make().notes.push(1);
    0
}}
"
    );
    let e = engine_with(&[("m", &src)]);
    for (f, needle, msg) in [
        ("out_of_bounds", "rows[3].push(2)", "index 3 out of bounds"),
        (
            "no_such_field",
            "o.missing.push(2)",
            "unknown field `.missing`",
        ),
        (
            "not_a_list",
            "o.id.push(2)",
            "`.push()` expects a list or string",
        ),
        (
            "unsupported",
            "o.notes.drain(0..1)",
            "range end index 1 out of range",
        ),
        ("temporary", "make().notes.push(1)", "push"),
    ] {
        let d = fails_data(&e, "m", f);
        let (line, col) = place_of(&src, needle);
        assert_eq!((d.line, d.col), (line, col), "{f}: {d}");
        assert!(d.message.contains(msg), "{f}: {d}");
    }
}

#[test]
fn a_reference_to_a_place_is_written_back_after_the_call() {
    let src = format!(
        "{TYPES}
fn bump(n: &mut i64) {{ *n += 10; }}
fn fill(v: &mut Vec<i64>) {{ v.push(1); }}
fn count(v: &Vec<i64>) -> usize {{ v.len() }}
pub fn element() -> Vec<i64> {{
    let mut v = vec![1, 2, 3];
    bump(&mut v[1]);
    v
}}
pub fn field_and_shared() -> (Vec<i64>, usize, usize) {{
    let mut b = Book::default();
    fill(&mut b.order.notes);
    fill(&mut b.order.notes);
    let n = count(&b.order.notes);
    let m = count(&b.totals);
    (b.order.notes, n, m)
}}
"
    );
    let e = engine_with(&[("m", &src)]);
    assert_eq!(show_data(&e, "m", "element"), "[1, 12, 3]");
    assert_eq!(show_data(&e, "m", "field_and_shared"), "([1, 1], 2, 0)");
}

#[test]
fn a_declared_method_writes_back_its_mut_reference_arguments() {
    let src = format!(
        "{TYPES}
impl Order {{
    pub fn move_notes(&mut self, to: &mut Vec<i64>) {{ to.extend(self.notes.clone()); self.notes = Vec::new(); }}
}}
pub fn to_local() -> (Vec<i64>, Vec<i64>) {{
    let mut o = Order::default();
    o.notes.push(1);
    let mut out = Vec::new();
    o.move_notes(&mut out);
    (o.notes, out)
}}
pub fn to_a_field() -> (Vec<i64>, Vec<i64>) {{
    let mut o = Order::default();
    o.notes.push(2);
    let mut b = Book::default();
    o.move_notes(&mut b.totals);
    (o.notes, b.totals)
}}
"
    );
    let e = engine_with(&[("m", &src)]);
    assert_eq!(show_data(&e, "m", "to_local"), "([], [1])");
    assert_eq!(show_data(&e, "m", "to_a_field"), "([], [2])");
}
