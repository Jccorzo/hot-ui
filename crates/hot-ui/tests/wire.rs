//! The wire codec against the real thing: every declaration here is compiled twice, once as a
//! Rust type with `#[derive(Serialize, Deserialize)]` and once as interpreted source in a
//! `HotEngine` module, and the codec's bytes and JSON must be exactly serde's. Then hostile
//! input: every malformed or oversized encoding is a clean error.

#![cfg(feature = "wire")]

use std::collections::{BTreeMap, HashMap};
use std::fmt::Debug;
use std::rc::Rc;

use hot_ui::types::{TypeHint, TypeRegistry};
use hot_ui::wire::{
    declaration_diagnostics, decode_json, decode_postcard, encode_json, encode_postcard, WireError,
    WireLimits, WireType,
};
use hot_ui::{
    Ctx, EvalLimits, HostTable, HotDiagnostic, HotEngine, HotVal, LocalStateHandle, RtVal,
    UiBackend,
};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

/// Declares the items as Rust types and keeps their source for the interpreted module.
macro_rules! both {
    ($name:ident { $($items:item)* }) => {
        $($items)*
        const $name: &str = stringify!($($items)*);
    };
}

both!(PRIMS {
    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    pub struct Prims {
        pub a: u8,
        pub b: u16,
        pub c: u32,
        pub d: u64,
        pub e: u128,
        pub f: usize,
        pub g: i8,
        pub h: i16,
        pub i: i32,
        pub j: i64,
        pub k: i128,
        pub l: isize,
        pub m: f32,
        pub n: f64,
        pub o: bool,
        pub p: char,
        pub q: String,
    }
});

both!(CONTAINERS {
    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    pub struct Containers {
        pub v: Vec<u16>,
        pub o: Option<i32>,
        pub n: Option<String>,
        pub b: Box<i64>,
        pub t: (u8, String, bool),
        pub a: [i16; 3],
        pub h: HashMap<String, u32>,
        pub m: BTreeMap<u64, String>,
        pub r: Result<u8, String>,
        pub e: Vec<Vec<u8>>,
        pub u: (),
        pub nested: Option<Option<u8>>,
    }
});

both!(ORDERS {
    pub type Lines = Vec<Line>;

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    pub struct Line {
        pub sku: String,
        pub qty: u16,
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    pub enum Status {
        Draft,
        Paid(i64),
        Split(u8, u8),
        Shipped { carrier: String, days: u32 },
        Empty(),
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    pub struct Note(pub String);

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    pub struct Point(pub i32, pub i32);

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    pub struct Tag;

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    pub struct Order {
        pub id: u64,
        pub lines: Lines,
        pub status: Status,
        pub note: Option<Box<Note>>,
        pub at: Point,
        pub tag: Tag,
        pub history: Vec<Status>,
    }
});

both!(ATTRS {
    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    #[serde(rename_all = "camelCase")]
    pub struct Account {
        #[serde(rename = "ident", alias = "accountId")]
        pub account_id: u32,
        pub display_name: String,
        #[serde(skip)]
        pub cached: i64,
        #[serde(default)]
        pub tags: Vec<String>,
        pub r#type: u8,
        pub kind: Kind,
        pub id: Id,
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    #[serde(rename_all = "snake_case", rename_all_fields = "UPPERCASE")]
    pub enum Kind {
        PersonalAccount,
        #[serde(rename = "biz", alias = "business")]
        Business { tax_code: String },
        SharedWith(u8),
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    #[serde(transparent)]
    pub struct Id {
        pub raw: u64,
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    #[serde(deny_unknown_fields)]
    pub struct Strict {
        pub a: u8,
    }
});

both!(TREE {
    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    pub struct Node {
        pub next: Option<Box<Node>>,
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    pub struct Units {
        pub items: Vec<()>,
    }
});

/// A backend without UI, to run functions that build values.
#[derive(Clone)]
struct Data(Rc<HostTable<Data>>);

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

fn engine(module: &str, src: &str) -> HotEngine {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    if let Err(errs) = e.upsert_module(module, src) {
        panic!("module does not compile: {errs:?}");
    }
    e
}

fn call(e: &HotEngine, module: &str, f: &str) -> HotVal {
    let backend = Data(Rc::new(HostTable::new()));
    match e.call(&backend, module, f, Vec::new(), None, None, &mut ()) {
        Ok(v) => v.into_hot().unwrap_or(HotVal::Unit),
        Err(d) => panic!("{f} failed: {d}"),
    }
}

fn limits() -> WireLimits {
    WireLimits::default()
}

/// The full round trip of `value` through type `ty` of `module`: the codec decodes serde's
/// bytes and JSON, and encodes them back exactly; serde reads the codec's output back to
/// `value`. Returns the decoded value.
fn same<T>(e: &HotEngine, module: &str, ty: &str, value: &T) -> HotVal
where
    T: Serialize + DeserializeOwned + PartialEq + Debug,
{
    let bytes = postcard::to_allocvec(value).unwrap();
    let json = serde_json::to_string(value).unwrap();
    e.with_types(|reg| {
        let id = reg.lookup(module, ty).expect("declared");
        let hv = decode_postcard(reg, id, &bytes, &limits())
            .unwrap_or_else(|err| panic!("decode {ty} from {bytes:?}: {err}"));
        assert_eq!(
            encode_postcard(reg, id, &hv).unwrap(),
            bytes,
            "postcard of {value:?}"
        );
        assert_eq!(
            encode_json(reg, id, &hv).unwrap(),
            json,
            "JSON of {value:?}"
        );
        // JSON reads back as serde reads it (which, for floats and `Some(None)`, is not always
        // the value written).
        let from_json = decode_json(reg, id, &json, &limits())
            .unwrap_or_else(|err| panic!("decode {ty} from {json}: {err}"));
        let serde_read: T = serde_json::from_str(&json).unwrap();
        assert_eq!(
            encode_postcard(reg, id, &from_json).unwrap(),
            postcard::to_allocvec(&serde_read).unwrap(),
            "JSON {json} read as serde reads it"
        );
        let back: T = postcard::from_bytes(&encode_postcard(reg, id, &hv).unwrap()).unwrap();
        assert_eq!(&back, value);
        let back: T = serde_json::from_str(&encode_json(reg, id, &hv).unwrap()).unwrap();
        assert_eq!(back, serde_read);
        hv
    })
}

fn prims(i: u8) -> Prims {
    match i {
        0 => Prims {
            a: 0,
            b: 0,
            c: 0,
            d: 0,
            e: 0,
            f: 0,
            g: 0,
            h: 0,
            i: 0,
            j: 0,
            k: 0,
            l: 0,
            m: 0.0,
            n: 0.0,
            o: false,
            p: '\0',
            q: String::new(),
        },
        1 => Prims {
            a: u8::MAX,
            b: u16::MAX,
            c: u32::MAX,
            d: u64::MAX,
            e: u128::from(u64::MAX),
            f: usize::MAX,
            g: i8::MAX,
            h: i16::MAX,
            i: i32::MAX,
            j: i64::MAX,
            k: i128::from(i64::MAX),
            l: isize::MAX,
            m: f32::MAX,
            n: f64::MAX,
            o: true,
            p: char::MAX,
            q: "naïve ✓ text".into(),
        },
        2 => Prims {
            a: 128,
            b: 128,
            c: 1 << 31,
            d: (i64::MAX as u64) + 1,
            e: 1 << 63,
            f: 300,
            g: i8::MIN,
            h: i16::MIN,
            i: i32::MIN,
            j: i64::MIN,
            k: i128::from(i64::MIN),
            l: isize::MIN,
            m: f32::MIN_POSITIVE,
            n: -1.5e-300,
            o: false,
            p: 'é',
            q: "\"quoted\"\n".into(),
        },
        _ => Prims {
            a: 127,
            b: 16_384,
            c: 2_097_151,
            d: 127,
            e: 128,
            f: 16_383,
            g: -1,
            h: -64,
            i: -65,
            j: -8_192,
            k: -1,
            l: 63,
            m: 1.1,
            n: 0.1,
            o: true,
            p: 'x',
            q: "x".repeat(200),
        },
    }
}

#[test]
fn every_primitive_width_matches_serde_at_its_bounds() {
    let e = engine("p", PRIMS);
    for i in 0..4 {
        same(&e, "p", "Prims", &prims(i));
    }
}

#[test]
fn u64_above_i64_max_is_decoded_as_its_value() {
    let e = engine("p", PRIMS);
    let hv = same(&e, "p", "Prims", &prims(1));
    assert_eq!(
        format!("{:?}", hv.field("d").unwrap()),
        "18446744073709551615"
    );
    assert_eq!(
        format!("{:?}", hv.field("e").unwrap()),
        "18446744073709551615"
    );
    assert_eq!(
        format!("{:?}", hv.field("f").unwrap()),
        "18446744073709551615"
    );
    let hv = same(&e, "p", "Prims", &prims(2));
    assert_eq!(
        format!("{:?}", hv.field("d").unwrap()),
        "9223372036854775808"
    );
    // Interpreted code reads the decoded value, and what it computes encodes as that value.
    let e2 = engine(
        "q",
        &format!(
            "{PRIMS}\npub fn read(p: Prims) -> (String, bool, u64) {{ (p.d.to_string(), p.d > 1, p.d - 1) }}
pub fn big() -> u64 {{ (0 - 1) as u64 }}
pub fn lit() -> u64 {{ 18446744073709551615 }}
pub fn negative() -> i64 {{ -1 }}"
        ),
    );
    let backend = Data(Rc::new(HostTable::new()));
    let decoded = e2.with_types(|reg| {
        let id = reg.lookup("q", "Prims").unwrap();
        let bytes = postcard::to_allocvec(&prims(1)).unwrap();
        decode_postcard(reg, id, &bytes, &limits()).unwrap()
    });
    let read = e2
        .call(
            &backend,
            "q",
            "read",
            vec![RtVal::Data(decoded)],
            None,
            None,
            &mut (),
        )
        .unwrap();
    assert_eq!(
        format!("{:?}", read.as_hot().unwrap()),
        r#"("18446744073709551615", true, 18446744073709551614)"#
    );
    let u64_hint = TypeHint::UInt { bits: 64 };
    e2.with_types(|reg| {
        let ty = WireType::Hint {
            module: "q",
            hint: &u64_hint,
        };
        for f in ["big", "lit"] {
            let v = call(&e2, "q", f);
            assert_eq!(
                encode_postcard(reg, ty, &v).unwrap(),
                postcard::to_allocvec(&u64::MAX).unwrap(),
                "{f}"
            );
            assert_eq!(encode_json(reg, ty, &v).unwrap(), u64::MAX.to_string());
        }
        // A negative integer is not a `u64`: out of range, as for `u8` .. `u32`.
        let err = encode_postcard(reg, ty, &call(&e2, "q", "negative")).unwrap_err();
        assert!(matches!(err, WireError::OutOfRange { .. }), "{err}");
    });
}

#[test]
fn integers_beyond_64_bits_are_errors() {
    let reg = TypeRegistry::new();
    let u128_hint = TypeHint::UInt { bits: 128 };
    let i128_hint = TypeHint::Int { bits: 128 };
    let ty = |hint| WireType::Hint { module: "m", hint };
    let bytes = postcard::to_allocvec(&(u128::from(u64::MAX) + 1)).unwrap();
    let err = decode_postcard(&reg, ty(&u128_hint), &bytes, &limits()).unwrap_err();
    assert!(matches!(err, WireError::OutOfRange { .. }), "{err}");
    let bytes = postcard::to_allocvec(&(i128::from(i64::MIN) - 1)).unwrap();
    let err = decode_postcard(&reg, ty(&i128_hint), &bytes, &limits()).unwrap_err();
    assert!(err.to_string().contains("64 bits"), "{err}");
    let err = decode_json(&reg, ty(&u128_hint), "18446744073709551616", &limits()).unwrap_err();
    assert!(matches!(err, WireError::OutOfRange { .. }), "{err}");
}

fn containers() -> Containers {
    Containers {
        v: vec![0, 1, 300, u16::MAX],
        o: Some(-7),
        n: None,
        b: Box::new(i64::MIN),
        t: (255, "t".into(), true),
        a: [-1, 0, i16::MAX],
        h: HashMap::from([("only".to_string(), 99)]),
        m: BTreeMap::from([
            (u64::MAX, "max".to_string()),
            (0, "zero".to_string()),
            (1 << 63, "mid".to_string()),
            (5, "five".to_string()),
        ]),
        r: Err("bad".into()),
        e: vec![vec![], vec![1, 2, 3]],
        u: (),
        nested: Some(None),
    }
}

#[test]
fn every_container_kind_matches_serde() {
    let e = engine("c", CONTAINERS);
    let hv = same(&e, "c", "Containers", &containers());
    // The BTreeMap reads in key order, with `u64::MAX` last.
    let HotVal::List(m) = hv.field("m").unwrap() else {
        panic!("map as a list")
    };
    assert_eq!(m.len(), 4);
    assert_eq!(m[3].field("0").and_then(HotVal::as_u64), Some(u64::MAX));
    assert_eq!(m[2].field("0").and_then(HotVal::as_u64), Some(1 << 63));
    let mut other = containers();
    other.r = Ok(3);
    other.o = None;
    other.n = Some(String::new());
    other.h = HashMap::new();
    other.m = BTreeMap::new();
    other.nested = Some(Some(0));
    same(&e, "c", "Containers", &other);
}

#[test]
fn a_map_with_several_entries_decodes_whatever_order_serde_wrote() {
    let e = engine("c", CONTAINERS);
    let mut c = containers();
    c.nested = None;
    c.h = (0..20).map(|i| (format!("k{i}"), i)).collect();
    let bytes = postcard::to_allocvec(&c).unwrap();
    e.with_types(|reg| {
        let id = reg.lookup("c", "Containers").unwrap();
        let hv = decode_postcard(reg, id, &bytes, &limits()).unwrap();
        let back: Containers =
            postcard::from_bytes(&encode_postcard(reg, id, &hv).unwrap()).unwrap();
        assert_eq!(back, c);
        let back: Containers = serde_json::from_str(&encode_json(reg, id, &hv).unwrap()).unwrap();
        assert_eq!(back, c);
    });
}

fn order() -> Order {
    Order {
        id: 42,
        lines: vec![
            Line {
                sku: "a-1".into(),
                qty: 3,
            },
            Line {
                sku: "b-2".into(),
                qty: 1000,
            },
        ],
        status: Status::Shipped {
            carrier: "post".into(),
            days: 2,
        },
        note: Some(Box::new(Note("fragile".into()))),
        at: Point(-5, 7),
        tag: Tag,
        history: vec![
            Status::Draft,
            Status::Paid(-12),
            Status::Split(1, 2),
            Status::Empty(),
        ],
    }
}

#[test]
fn nested_structs_and_every_variant_kind_match_serde() {
    let e = engine("o", ORDERS);
    same(&e, "o", "Order", &order());
    for status in [
        Status::Draft,
        Status::Paid(i64::MAX),
        Status::Split(0, 255),
        Status::Shipped {
            carrier: String::new(),
            days: u32::MAX,
        },
        Status::Empty(),
    ] {
        same(&e, "o", "Status", &status);
    }
    same(&e, "o", "Tag", &Tag);
    same(&e, "o", "Point", &Point(i32::MIN, i32::MAX));
    same(&e, "o", "Note", &Note("n".into()));
}

#[test]
fn values_the_vm_builds_encode_like_the_compiled_type() {
    let src = format!(
        "{ORDERS}\n{}",
        r#"
pub fn sample() -> Order {
    Order {
        id: 42,
        lines: vec![Line { sku: "a-1".to_string(), qty: 3 }, Line { sku: "b-2".to_string(), qty: 1000 }],
        status: Status::Shipped { carrier: "post".to_string(), days: 2 },
        note: None,
        at: Point(-5, 7),
        tag: Tag,
        history: vec![Status::Draft, Status::Paid(-12), Status::Split(1, 2), Status::Empty()],
    }
}
pub fn qty_of(o: Order) -> u16 {
    let total: u16 = o.lines.iter().map(|l| l.qty).sum();
    total + o.at.1 as u16
}
"#
    );
    let e = engine("o", &src);
    let built = call(&e, "o", "sample");
    let mut want = order();
    want.note = None;
    e.with_types(|reg| {
        let id = reg.lookup("o", "Order").unwrap();
        assert_eq!(
            encode_postcard(reg, id, &built).unwrap(),
            postcard::to_allocvec(&want).unwrap()
        );
        assert_eq!(
            encode_json(reg, id, &built).unwrap(),
            serde_json::to_string(&want).unwrap()
        );
    });
    // A decoded value is an ordinary value to interpreted code.
    let decoded = e.with_types(|reg| {
        let id = reg.lookup("o", "Order").unwrap();
        decode_postcard(reg, id, &postcard::to_allocvec(&want).unwrap(), &limits()).unwrap()
    });
    assert_eq!(decoded, built);
    let backend = Data(Rc::new(HostTable::new()));
    let v = e
        .call(
            &backend,
            "o",
            "qty_of",
            vec![RtVal::Data(decoded)],
            None,
            None,
            &mut (),
        )
        .unwrap_or_else(|d| panic!("{d}"));
    assert_eq!(v.as_hot(), Some(&HotVal::Int(1010)));
}

#[test]
fn types_given_as_written_encode_too() {
    let e = engine("o", ORDERS);
    let hint = TypeHint::Vec(Box::new(TypeHint::Named(vec!["Line".into()])));
    let lines = order().lines;
    let bytes = postcard::to_allocvec(&lines).unwrap();
    e.with_types(|reg| {
        let ty = WireType::Hint {
            module: "o",
            hint: &hint,
        };
        let hv = decode_postcard(reg, ty, &bytes, &limits()).unwrap();
        assert_eq!(encode_postcard(reg, ty, &hv).unwrap(), bytes);
        // The alias resolves to the same type.
        let alias = TypeHint::Named(vec!["Lines".into()]);
        let ty = WireType::Hint {
            module: "o",
            hint: &alias,
        };
        assert_eq!(encode_postcard(reg, ty, &hv).unwrap(), bytes);
    });
}

fn account() -> Account {
    Account {
        account_id: 7,
        display_name: "Ada".into(),
        cached: 0,
        tags: vec!["x".into()],
        r#type: 2,
        kind: Kind::Business {
            tax_code: "T-1".into(),
        },
        id: Id { raw: u64::MAX },
    }
}

#[test]
fn supported_serde_attributes_match_serde() {
    let e = engine("a", ATTRS);
    let hv = same(&e, "a", "Account", &account());
    // A skipped field is not on the wire and decodes to its default.
    assert_eq!(hv.field("cached"), Some(&HotVal::Int(0)));
    for kind in [Kind::PersonalAccount, Kind::SharedWith(3)] {
        let mut a = account();
        a.kind = kind;
        same(&e, "a", "Account", &a);
    }
    same(&e, "a", "Id", &Id { raw: 5 });
    same(&e, "a", "Strict", &Strict { a: 1 });
    e.with_types(|reg| {
        let id = reg.lookup("a", "Account").unwrap();
        // Aliases, a missing `#[serde(default)]` field, and unknown fields, as serde reads them.
        let text = r#"{"accountId":7,"displayName":"Ada","type":2,"extra":[1,{"x":null}],
                       "kind":{"business":{"TAX_CODE":"T-1"}},"id":18446744073709551615}"#;
        let hv = decode_json(reg, id, text, &limits()).unwrap();
        let back: Account = serde_json::from_str(&encode_json(reg, id, &hv).unwrap()).unwrap();
        let want: Account = serde_json::from_str(text).unwrap();
        assert_eq!(back, want);
        let err = decode_json(reg, id, r#"{"ident":1}"#, &limits()).unwrap_err();
        assert!(err.to_string().contains("missing field"), "{err}");
        let strict = reg.lookup("a", "Strict").unwrap();
        let err = decode_json(reg, strict, r#"{"a":1,"b":2}"#, &limits()).unwrap_err();
        assert!(err.to_string().contains("unknown field `b`"), "{err}");
        serde_json::from_str::<Strict>(r#"{"a":1,"b":2}"#).unwrap_err();
    });
}

const UNSUPPORTED: &str = r#"
pub struct Plain {
    pub a: u8,
}

pub struct Flat {
    pub a: u8,
    #[serde(flatten)]
    pub rest: Plain,
}

#[serde(tag = "type")]
pub enum Tagged {
    A,
}
"#;

#[test]
fn unsupported_serde_attributes_are_reported_where_written() {
    let e = engine("u", UNSUPPORTED);
    e.with_types(|reg| {
        let diags = declaration_diagnostics(reg, "u");
        let found: Vec<(u32, u32, bool)> = diags
            .iter()
            .map(|d| (d.line, d.col, d.message.contains("not supported")))
            .collect();
        assert_eq!(found, vec![(8, 13, true), (12, 9, true)], "{diags:#?}");
        assert!(diags[0].message.contains("#[serde(flatten)]"));
        assert_eq!(diags[0].file.to_str(), Some("u.rs"));
        let flat = reg.lookup("u", "Flat").unwrap();
        let err = encode_postcard(reg, flat, &HotVal::Unit).unwrap_err();
        assert!(
            matches!(&err, WireError::UnsupportedAttribute { line: 8, attr, .. } if attr == "#[serde(flatten)]"),
            "{err}"
        );
        assert!(err.to_string().starts_with("u.rs:8:13: "), "{err}");
        let tagged = reg.lookup("u", "Tagged").unwrap();
        decode_json(reg, tagged, r#"{"type":"A"}"#, &limits()).unwrap_err();
        // The other types of the module are unaffected.
        let plain = reg.lookup("u", "Plain").unwrap();
        let v = decode_postcard(reg, plain, &[9], &limits()).unwrap();
        assert_eq!(encode_postcard(reg, plain, &v).unwrap(), vec![9]);
    });
}

#[test]
fn changing_a_serde_attribute_makes_a_new_type_version() {
    let mut e = engine("v", "pub struct S { pub a: u8 }");
    let before = e.with_types(|reg| reg.lookup("v", "S").unwrap());
    e.upsert_module(
        "v",
        "#[serde(rename_all = \"UPPERCASE\")]\npub struct S { pub a: u8 }",
    )
    .unwrap();
    let after = e.with_types(|reg| reg.lookup("v", "S").unwrap());
    assert_ne!(before, after);
    e.with_types(|reg| {
        let v = decode_json(reg, after, r#"{"A":1}"#, &limits()).unwrap();
        assert_eq!(encode_json(reg, after, &v).unwrap(), r#"{"A":1}"#);
    });
}

#[test]
fn encoding_a_value_that_does_not_fit_names_the_place() {
    let e = engine("o", ORDERS);
    let mut good = None;
    e.with_types(|reg| {
        let id = reg.lookup("o", "Order").unwrap();
        good = Some(
            decode_postcard(
                reg,
                id,
                &postcard::to_allocvec(&order()).unwrap(),
                &limits(),
            )
            .unwrap(),
        );
    });
    let good = good.unwrap();
    let with_qty = |qty: HotVal| {
        let mut v = good.clone();
        let lines = v.field_mut("lines").unwrap();
        let HotVal::List(items) = lines else { panic!() };
        let items = Rc::make_mut(items);
        *items[1].field_mut("qty").unwrap() = qty;
        v
    };
    e.with_types(|reg| {
        let id = reg.lookup("o", "Order").unwrap();
        let err = encode_postcard(reg, id, &with_qty(HotVal::Int(70_000))).unwrap_err();
        assert!(
            matches!(&err, WireError::OutOfRange { path, ty, .. } if path == "Order.lines[1].qty" && ty == "u16"),
            "{err:?}"
        );
        let err = encode_json(reg, id, &with_qty(HotVal::str("3"))).unwrap_err();
        assert!(
            matches!(&err, WireError::Mismatch { path, .. } if path == "Order.lines[1].qty"),
            "{err:?}"
        );
        let err = encode_postcard(reg, id, &HotVal::Int(1)).unwrap_err();
        assert!(matches!(err, WireError::Mismatch { .. }), "{err}");
    });
}

fn decode_err(e: &HotEngine, module: &str, ty: &str, bytes: &[u8], l: &WireLimits) -> WireError {
    e.with_types(|reg| {
        let id = reg.lookup(module, ty).unwrap();
        match decode_postcard(reg, id, bytes, l) {
            Ok(v) => panic!("{bytes:?} decoded to {v:?}"),
            Err(err) => err,
        }
    })
}

#[test]
fn hostile_postcard_input_is_a_clean_error() {
    let e = engine("o", ORDERS);
    let good = postcard::to_allocvec(&order()).unwrap();
    // Every truncation of a valid encoding.
    for n in 0..good.len() {
        let err = decode_err(&e, "o", "Order", &good[..n], &limits());
        assert!(matches!(err, WireError::Malformed { .. }), "{n}: {err}");
    }
    // Trailing bytes.
    let mut long = good.clone();
    long.push(0);
    assert_eq!(
        decode_err(&e, "o", "Order", &long, &limits()),
        WireError::TrailingBytes { count: 1 }
    );
    // A variant index past the end.
    let err = decode_err(&e, "o", "Status", &[9], &limits());
    assert!(err.to_string().contains("variant index 9"), "{err}");
    // A list claiming 2^32 items in five bytes: nothing is reserved for the claim, and the
    // input ends.
    let err = decode_err(
        &e,
        "o",
        "Order",
        &[0, 0x80, 0x80, 0x80, 0x80, 0x10],
        &limits(),
    );
    assert!(
        matches!(&err, WireError::Malformed { path, .. } if path == "Order.lines[0].sku"),
        "{err:?}"
    );
    // A claim the input could hold, over the collection limit: refused before any item.
    let list = TypeHint::Vec(Box::new(TypeHint::UInt { bits: 8 }));
    let mut claim = vec![0xF0, 0xA2, 0x04]; // 70,000
    claim.extend(std::iter::repeat_n(7u8, 70_000));
    let err = e
        .with_types(|reg| {
            let ty = WireType::Hint {
                module: "o",
                hint: &list,
            };
            decode_postcard(reg, ty, &claim, &limits())
        })
        .unwrap_err();
    assert!(
        matches!(
            err,
            WireError::LimitExceeded {
                limit: "max_collection_len",
                requested: Some(70_000),
                ..
            }
        ),
        "{err}"
    );
    // A list claiming 60,000 items with two bytes behind it.
    let err = decode_err(&e, "o", "Order", &[0, 0xE0, 0xD4, 0x03, 1, 2], &limits());
    assert!(matches!(err, WireError::Malformed { .. }), "{err}");
    // Bad UTF-8 in a string.
    let err = decode_err(&e, "o", "Line", &[2, 0xC3, 0x28, 1], &limits());
    assert!(matches!(err, WireError::Malformed { .. }), "{err}");
    // An over-long varint.
    let mut overlong = vec![0xFF; 11];
    overlong.push(0);
    let err = decode_err(&e, "o", "Order", &overlong, &limits());
    assert!(matches!(err, WireError::Malformed { .. }), "{err}");
    // Input over `max_bytes`.
    let err = decode_err(
        &e,
        "o",
        "Order",
        &good,
        &WireLimits::default().with_max_bytes(4),
    );
    assert!(
        matches!(
            err,
            WireError::LimitExceeded {
                limit: "max_bytes",
                ..
            }
        ),
        "{err}"
    );

    let p = engine("p", PRIMS);
    let mut bytes = postcard::to_allocvec(&prims(0)).unwrap();
    let bool_at = bytes.len() - 3; // `o`, then `p` (one-byte char) and `q` (empty string)
    bytes[bool_at] = 2;
    let err = decode_err(&p, "p", "Prims", &bytes, &limits());
    assert!(matches!(err, WireError::Malformed { .. }), "{err}");

    let c = engine("c", CONTAINERS);
    let mut bytes = postcard::to_allocvec(&containers()).unwrap();
    let opt_at = 1 + 1 + 1 + 2 + 3; // `v`: 4 items (len, 0, 1, 300 as 2 bytes, MAX as 3 bytes)
    assert_eq!(bytes[opt_at], 1, "the `Some` tag of `o`");
    bytes[opt_at] = 2;
    let err = decode_err(&c, "c", "Containers", &bytes, &limits());
    assert!(matches!(err, WireError::Malformed { .. }), "{err}");
}

#[test]
fn depth_and_value_count_are_bounded() {
    let e = engine("t", TREE);
    // 100 nested `Some`s.
    let mut deep = vec![1u8; 100];
    deep.push(0);
    let err = decode_err(&e, "t", "Node", &deep, &limits());
    assert!(
        matches!(
            err,
            WireError::LimitExceeded {
                limit: "max_depth",
                ..
            }
        ),
        "{err}"
    );
    let ok = decode_err(
        &e,
        "t",
        "Node",
        &deep[..],
        &WireLimits::default().with_max_depth(8),
    );
    assert!(matches!(ok, WireError::LimitExceeded { .. }));
    // A shallow tree decodes.
    e.with_types(|reg| {
        let id = reg.lookup("t", "Node").unwrap();
        decode_postcard(reg, id, &[1, 1, 0], &limits()).unwrap();
    });
    // 60,000 units take no bytes at all; the value budget stops them.
    let err = decode_err(
        &e,
        "t",
        "Units",
        &[0xE0, 0xD4, 0x03],
        &WireLimits::default().with_max_values(1000),
    );
    assert!(
        matches!(
            err,
            WireError::LimitExceeded {
                limit: "max_values",
                ..
            }
        ),
        "{err}"
    );
    // JSON nesting is bounded the same way.
    let text = format!("{}null{}", "{\"next\":".repeat(100), "}".repeat(100));
    e.with_types(|reg| {
        let id = reg.lookup("t", "Node").unwrap();
        let err = decode_json(reg, id, &text, &limits()).unwrap_err();
        assert!(
            matches!(
                err,
                WireError::LimitExceeded {
                    limit: "max_depth",
                    ..
                }
            ),
            "{err}"
        );
    });
}

#[test]
fn hostile_json_is_a_clean_error() {
    let e = engine("o", ORDERS);
    e.with_types(|reg| {
        let line = reg.lookup("o", "Line").unwrap();
        for text in [
            r#"{"sku":"a","qty":70000}"#,
            r#"{"sku":"a","qty":-1}"#,
            r#"{"sku":"a","qty":1.5}"#,
            r#"{"sku":"a"}"#,
            r#"{"sku":"a","qty":1,"qty":2}"#,
            r#"{"sku":"a","qty":1} x"#,
            r#"["a"]"#,
            r#"{"sku":"a","qty":1"#,
            "",
        ] {
            let err = decode_json(reg, line, text, &limits()).unwrap_err();
            assert!(
                serde_json::from_str::<Line>(text).is_err(),
                "serde accepts {text}"
            );
            let _ = err.to_string();
        }
        let status = reg.lookup("o", "Status").unwrap();
        let err = decode_json(reg, status, r#""Nope""#, &limits()).unwrap_err();
        assert!(err.to_string().contains("unknown variant `Nope`"), "{err}");
        // A list longer than the limit.
        let err = decode_json(
            reg,
            line,
            r#"{"sku":"a","qty":1}"#,
            &WireLimits::default().with_max_bytes(3),
        )
        .unwrap_err();
        assert!(matches!(err, WireError::LimitExceeded { .. }));
        let list = TypeHint::Vec(Box::new(TypeHint::UInt { bits: 8 }));
        let ty = WireType::Hint {
            module: "o",
            hint: &list,
        };
        let err = decode_json(
            reg,
            ty,
            "[1,2,3,4,5]",
            &WireLimits::default().with_max_collection_len(4),
        )
        .unwrap_err();
        assert!(
            matches!(
                err,
                WireError::LimitExceeded {
                    limit: "max_collection_len",
                    ..
                }
            ),
            "{err}"
        );
    });
}

#[test]
fn unknown_types_are_errors_not_guesses() {
    let e = engine(
        "g",
        "pub struct Page<T> { pub items: Vec<T> }\npub struct Host { pub c: Color }",
    );
    e.with_types(|reg| {
        let page = reg.lookup("g", "Page").unwrap();
        let err = decode_postcard(reg, page, &[1, 5], &limits()).unwrap_err();
        assert!(
            matches!(&err, WireError::UnknownType { ty, .. } if ty == "T"),
            "{err}"
        );
        let host = reg.lookup("g", "Host").unwrap();
        let err = encode_json(reg, host, &HotVal::Unit).unwrap_err();
        assert!(matches!(
            err,
            WireError::Mismatch { .. } | WireError::UnknownType { .. }
        ));
    });
}

both!(SHARED {
    #[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
    pub struct Sku {
        pub code: String,
    }
    pub type Key = u64;
});

#[derive(Serialize, Deserialize, Debug, PartialEq, Clone)]
pub struct Basket {
    pub id: Key,
    pub skus: Vec<Sku>,
    pub keyed: BTreeMap<Key, Sku>,
}

/// `Basket` as a module that imports `Sku` and `Key` (as `K`) from `shared` declares it.
const BASKET: &str = r#"
use crate::shared::{Sku, Key as K};
use crate::shared;
#[derive(Serialize, Deserialize, Default)]
pub struct Basket { pub id: K, pub skus: Vec<Sku>, pub keyed: BTreeMap<K, shared::Sku> }
pub fn sample() -> Basket {
    Basket { id: 18446744073709551615, skus: vec![Sku { code: "a".to_string() }], ..Default::default() }
}
"#;

#[test]
fn names_imported_with_use_encode_like_the_compiled_type() {
    let mut e = HotEngine::new(EvalLimits::DEFAULT);
    e.upsert_module("shared", SHARED).unwrap();
    e.upsert_module("basket", BASKET).unwrap();
    let value = Basket {
        id: u64::MAX,
        skus: vec![Sku { code: "a".into() }, Sku { code: "b".into() }],
        keyed: BTreeMap::from([(2, Sku { code: "x".into() }), (1, Sku { code: "y".into() })]),
    };
    let bytes = postcard::to_allocvec(&value).unwrap();
    let json = serde_json::to_string(&value).unwrap();
    e.with_types(|reg| {
        let id = reg.lookup("basket", "Basket").expect("Basket");
        let hv = decode_postcard(reg, WireType::Declared(id), &bytes, &limits()).unwrap();
        assert_eq!(
            encode_postcard(reg, WireType::Declared(id), &hv).unwrap(),
            bytes
        );
        assert_eq!(encode_json(reg, WireType::Declared(id), &hv).unwrap(), json);
        assert_eq!(
            decode_json(reg, WireType::Declared(id), &json, &limits()).unwrap(),
            hv
        );
        // A type as written in the importing module.
        for written in ["Sku", "shared::Sku", "crate::shared::Sku"] {
            let path = written.split("::").map(String::from).collect();
            let hint = TypeHint::Vec(Box::new(TypeHint::Named(path)));
            let ty = WireType::Hint {
                module: "basket",
                hint: &hint,
            };
            let skus = postcard::to_allocvec(&value.skus).unwrap();
            let hv = decode_postcard(reg, ty, &skus, &limits())
                .unwrap_or_else(|e| panic!("{written}: {e}"));
            assert_eq!(encode_postcard(reg, ty, &hv).unwrap(), skus, "{written}");
        }
        let key = TypeHint::Named(vec!["K".into()]);
        let ty = WireType::Hint {
            module: "basket",
            hint: &key,
        };
        let hv = decode_json(reg, ty, &u64::MAX.to_string(), &limits()).unwrap();
        assert_eq!(hv.as_u64(), Some(u64::MAX));
    });
    let built = call(&e, "basket", "sample");
    e.with_types(|reg| {
        let id = reg.lookup("basket", "Basket").unwrap();
        let expected = Basket {
            id: u64::MAX,
            skus: vec![Sku { code: "a".into() }],
            keyed: BTreeMap::new(),
        };
        assert_eq!(
            encode_postcard(reg, WireType::Declared(id), &built).unwrap(),
            postcard::to_allocvec(&expected).unwrap()
        );
    });
}
