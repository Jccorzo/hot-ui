//! Values of `#[derive(HotValue)]` types carry one shape per type, so interpreted field reads go
//! straight to their slot, while the type registry still treats them as compiled values.

#![cfg(feature = "dev")]

use std::rc::Rc;

use hot_ui::{EvalLimits, HotEngine, HotVal, HotValue, RtVal};

mod common;
use common::*;

#[derive(Clone, Debug, PartialEq, HotValue)]
struct Order {
    title: String,
    count: i64,
    tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, HotValue)]
struct Pair(i64, String);

fn order() -> Order {
    Order {
        title: "Order".into(),
        count: 3,
        tags: vec!["a".into(), "b".into()],
    }
}

fn shape_of(v: &HotVal) -> *const hot_ui::StructShape {
    let HotVal::Struct(s) = v else {
        panic!("not a struct: {v:?}")
    };
    // The public accessor names declared shapes only.
    assert!(s.shape().is_none());
    // The fields still carry their names, in declaration order.
    let names: Vec<&str> = s.fields.iter().map(|(n, _)| &**n).collect();
    assert!(
        names == ["title", "count", "tags"] || names == ["0", "1"],
        "{names:?}"
    );
    Rc::as_ptr(&s.fields[0].0).cast()
}

#[test]
fn values_of_one_type_share_their_field_names() {
    let a = order().to_hot();
    let b = order().to_hot();
    assert_eq!(shape_of(&a), shape_of(&b));
    assert_eq!(Order::from_hot(&a), Some(order()));
    let p = Pair(7, "x".into()).to_hot();
    let _ = shape_of(&p);
    assert_eq!(Pair::from_hot(&p), Some(Pair(7, "x".into())));
}

#[test]
fn field_reads_on_derived_values_go_to_their_slot() {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module(
        "m",
        r#"
fn describe(o: Order, p: Pair) -> String {
    let mut out = String::new();
    for _ in 0..3 {
        out.push_str(&format!("{} {} {} {};", o.title, o.count, o.tags.len(), p.1));
    }
    out
}
"#,
    )
    .expect("compiles");
    let backend = FakeBackend::new();
    let mut cx = FakeCx::default();
    let _ = hot_ui::vm::stats::take();
    let out = e
        .call(
            &backend,
            "m",
            "describe",
            vec![
                RtVal::Data(order().to_hot()),
                RtVal::Data(Pair(7, "x".into()).to_hot()),
            ],
            None,
            None,
            &mut cx,
        )
        .expect("runs");
    assert_eq!(out.as_str(), Some("Order 3 2 x;Order 3 2 x;Order 3 2 x;"));
    let stats = hot_ui::vm::stats::take();
    // Each of the four reads looks its field up by name once, then hits its slot.
    assert_eq!((stats.field_misses, stats.field_hits), (4, 8), "{stats:?}");
}
