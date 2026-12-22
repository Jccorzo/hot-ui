//! The program generator of the differential corpus: every case is a self-contained
//! `pub fn case_<id>() -> String` (plus helper items named after the case) over the shared
//! [`PRELUDE`], returning the `Debug` text of every variable that matters.
//!
//! Two halves:
//!
//! - **`&mut` programs** ([`MutCombo`]): a *target* place (what is borrowed) of some kind, a
//!   *binder* (how the `&mut` is bound, which may also turn the place's kind into another, as
//!   `iter_mut` turns a `Vec<i64>` into its `i64` elements), an *op* (what is done through
//!   it), a *context* (where it happens), an *exit* (how control leaves right after the op)
//!   and an *interference* (a shadowing name, an independent copy, a by-value call of a helper
//!   doing the same op). The selection is pairwise over the six dimensions (AETG-style greedy
//!   cover, deterministic), plus full crossings of `binder x context x exit`,
//!   `binder x interference x exit` and `target x binder x op`.
//! - **By-value programs** ([`ValCombo`]): no `&mut` to the variable in play; a copy goes
//!   through a function, a closure, a pattern or a loop binding of every parameter form and is
//!   changed there; the original must not change. Fully crossed.
//!
//! A case's id is a hash of its descriptor, so ids are stable when dimensions are added.

use std::collections::BTreeSet;

/// The items every case may use. Kept in the corpus file once, and prepended to every engine
/// module and to the rustc program.
pub const PRELUDE: &str = r#"#[derive(Debug, Clone, Default, PartialEq)]
pub struct S { pub n: i64, pub xs: Vec<i64>, pub name: String, pub o: Option<i64> }
#[derive(Debug, Clone, Default, PartialEq)]
pub struct W { pub k: i64, pub s: S, pub ss: Vec<S> }
#[derive(Debug, Clone, PartialEq)]
pub enum E { A, B(i64), C { v: Vec<i64> }, D(i64, Vec<i64>) }
impl S {
    pub fn inc(&mut self) { self.n += 10; self.xs.push(self.n); }
    pub fn grow(&mut self, k: i64) -> i64 { self.n += k; self.o = Some(self.n); self.n }
    pub fn stash(&mut self) { if let Some(k) = self.o.take() { self.xs.push(k); } }
    pub fn combo(&mut self) -> i64 { self.inc(); let g = self.grow(1); self.xs.push(g); self.stash(); self.total() }
    pub fn absorb(&mut self, other: &mut S) { self.n += other.n; other.n = 0; self.xs.push(other.xs.remove(0)); other.inc(); }
    pub fn feed(&mut self, r: &mut i64) -> i64 { *r += self.n; self.n += 1; *r }
    pub fn try_grow(&mut self) -> Option<i64> { let k = self.o?; self.n += k; self.o = None; Some(k) }
    pub fn total(&self) -> i64 { self.n + self.xs.len() as i64 }
    pub fn peek(&self) -> S { let mut c = self.clone(); c.inc(); c }
    pub fn make(k: i64) -> S { let mut s = mk_s(k); s.name.push('m'); s }
    pub fn touch(s: &mut S, k: i64) { s.n -= k; s.name.push('t'); }
    pub fn tick(self: &mut Self) -> i64 { self.n += 1; self.n }
    pub fn into_n(mut self) -> i64 { self.n *= 2; self.n }
    pub fn bumped(mut self) -> S { self.n += 100; self.name.push('b'); self }
}
pub fn mk_s(seed: i64) -> S { S { n: seed, xs: vec![seed, seed + 1], name: format!("s{seed}"), o: Some(seed * 10) } }
pub fn mk_w() -> W { W { k: 7, s: mk_s(1), ss: vec![mk_s(2), mk_s(3)] } }
pub fn bump(r: &mut i64) { *r += 1; }
pub fn push9(v: &mut Vec<i64>) { v.push(9); }
pub fn exclaim(s: &mut String) { s.push('!'); }
pub fn bump_opt(o: &mut Option<i64>) { if let Some(x) = o { *x += 1; } else { *o = Some(0); } }
pub fn bump_s(s: &mut S) { s.n += 1; }
pub fn apply_int(r: &mut i64, f: impl FnOnce(&mut i64)) { f(r) }
pub fn apply_vec(r: &mut Vec<i64>, f: impl FnOnce(&mut Vec<i64>)) { f(r) }
pub fn apply_str(r: &mut String, f: impl FnOnce(&mut String)) { f(r) }
pub fn apply_opt(r: &mut Option<i64>, f: impl FnOnce(&mut Option<i64>)) { f(r) }
pub fn apply_s(r: &mut S, f: impl FnOnce(&mut S)) { f(r) }
pub fn bump_f(r: &mut f64) { *r += 0.5; }
pub fn two(a: &mut i64, b: &mut i64) -> i64 { *a += 1; *b += *a; *a * 100 + *b }
#[derive(Debug, Clone, PartialEq)]
pub struct FH { pub n: i64, pub f: f64 }
#[derive(Debug, Clone, PartialEq)]
pub struct FW { pub k: i64, pub s: FH, pub ss: Vec<FH> }
pub fn mk_fh(seed: i64) -> FH { FH { n: seed, f: seed as f64 + 0.25 } }
pub fn mk_fw() -> FW { FW { k: 7, s: mk_fh(1), ss: vec![mk_fh(2), mk_fh(3)] } }
pub fn apply_f(r: &mut f64, f: impl FnOnce(&mut f64)) { f(r) }
#[derive(Debug, Clone, PartialEq)]
pub struct OH { pub n: i64, pub os: Option<S> }
#[derive(Debug, Clone, PartialEq)]
pub struct OW { pub k: i64, pub s: OH, pub ss: Vec<OH> }
pub fn mk_oh(seed: i64) -> OH { OH { n: seed, os: Some(mk_s(seed)) } }
pub fn mk_ow() -> OW { OW { k: 7, s: mk_oh(1), ss: vec![mk_oh(2), mk_oh(3)] } }
pub fn apply_os(r: &mut Option<S>, f: impl FnOnce(&mut Option<S>)) { f(r) }
#[derive(Debug, Clone, PartialEq)]
pub struct NH { pub n: i64, pub oo: Option<Option<i64>> }
#[derive(Debug, Clone, PartialEq)]
pub struct NW { pub k: i64, pub s: NH, pub ss: Vec<NH> }
pub fn mk_nh(seed: i64) -> NH { NH { n: seed, oo: Some(Some(seed)) } }
pub fn mk_nw() -> NW { NW { k: 7, s: mk_nh(1), ss: vec![mk_nh(2), mk_nh(3)] } }
pub fn apply_oo(r: &mut Option<Option<i64>>, f: impl FnOnce(&mut Option<Option<i64>>)) { f(r) }
#[derive(Debug, Clone, PartialEq)]
pub struct VH { pub n: i64, pub ss: Vec<S> }
#[derive(Debug, Clone, PartialEq)]
pub struct VW { pub k: i64, pub s: VH, pub ss: Vec<VH> }
pub fn mk_vh(seed: i64) -> VH { VH { n: seed, ss: vec![mk_s(seed), mk_s(seed + 1)] } }
pub fn mk_vw() -> VW { VW { k: 7, s: mk_vh(1), ss: vec![mk_vh(2), mk_vh(3)] } }
pub fn apply_vs(r: &mut Vec<S>, f: impl FnOnce(&mut Vec<S>)) { f(r) }
#[derive(Debug, Clone, PartialEq)]
pub struct EH { pub n: i64, pub e: E }
#[derive(Debug, Clone, PartialEq)]
pub struct EW { pub k: i64, pub s: EH, pub ss: Vec<EH> }
pub fn mk_eh(seed: i64) -> EH { EH { n: seed, e: E::D(seed, vec![seed, 2]) } }
pub fn mk_ew() -> EW { EW { k: 7, s: mk_eh(1), ss: vec![mk_eh(2), mk_eh(3)] } }
pub fn apply_e(r: &mut E, f: impl FnOnce(&mut E)) { f(r) }
"#;

/// Added to [`PRELUDE`] for cases whose source starts with [`BAG_MARK`]: a type whose own
/// methods have the names of builtin `Vec`, `Option` and `String` methods and do other things.
/// Kept out of the other cases' modules, since a declared name may change how the engine
/// compiles every call of that name.
pub const BAG_PRELUDE: &str = r#"#[derive(Debug, Clone, Default, PartialEq)]
pub struct Bag { pub items: Vec<i64>, pub n: i64 }
impl Bag {
    pub fn insert(&mut self, k: i64) -> i64 { self.items.push(k); self.n += k; self.n }
    pub fn get_or_insert(&mut self, k: i64) -> i64 { if self.n == 0 { self.n = k; } self.n += 1; self.n }
    pub fn take(&mut self) -> i64 { let k = self.n; self.n = -1; k }
    pub fn replace(&mut self, k: i64) -> i64 { let old = self.n; self.n = k; old }
    pub fn push(&mut self, k: i64) { self.items.insert(0, k); }
    pub fn pop(&mut self) -> i64 { self.n -= 1; self.n }
    pub fn clear(&mut self) { self.n = 0; }
    pub fn sort(&mut self) { self.items.sort(); self.items.reverse(); }
    pub fn len(&self) -> i64 { self.n * 10 + self.items.len() as i64 }
    pub fn swap(&mut self, a: i64, b: i64) { self.items.push(a); self.items.push(b); }
    pub fn remove(&mut self, k: i64) -> i64 { self.n -= k; self.items.remove(0) }
    pub fn retain(&mut self, k: i64) { self.items.retain(|e| *e != k); }
    pub fn first(&self) -> i64 { self.items[0] * 100 }
    pub fn map(&self, k: i64) -> i64 { self.n * k }
    pub fn as_mut(&mut self) -> i64 { self.n += 1000; self.n }
    pub fn unwrap(self) -> i64 { self.n + 5 }
    pub fn chain(&mut self, k: i64) -> i64 { self.n += k; self.n }
    pub fn count(&mut self) -> i64 { self.n += 7; self.n }
    pub fn get(&mut self, k: i64) -> i64 { self.items.push(k); self.n }
    pub fn last(&mut self) -> i64 { self.n += 8; self.n }
    pub fn iter(&mut self) -> i64 { self.n += 9; self.n }
    pub fn update(&mut self, k: i64) { self.n += k; }
}
#[derive(Debug, Clone, PartialEq)]
pub struct BH { pub n: i64, pub b: Bag }
#[derive(Debug, Clone, PartialEq)]
pub struct BW { pub k: i64, pub s: BH, pub ss: Vec<BH> }
pub fn mk_b(seed: i64) -> Bag { Bag { items: vec![seed, 5], n: seed } }
pub fn mk_bh(seed: i64) -> BH { BH { n: seed, b: mk_b(seed) } }
pub fn mk_bw() -> BW { BW { k: 7, s: mk_bh(1), ss: vec![mk_bh(2), mk_bh(3)] } }
pub fn apply_b(r: &mut Bag, f: impl FnOnce(&mut Bag)) { f(r) }
"#;

/// The first line of a case that needs [`BAG_PRELUDE`].
pub const BAG_MARK: &str = "// with Bag\n";

/// One generated program.
#[derive(Clone, Debug)]
pub struct Case {
    /// 8 hex digits, a hash of `desc`.
    pub id: String,
    /// `mut kind=.. target=..` or `val type=.. form=..`.
    pub desc: String,
    /// Helper items and the case function, without the prelude.
    pub source: String,
}

/// FNV-1a, 32 bits: the case id of a descriptor.
pub fn case_id(desc: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in desc.bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{h:08x}")
}

/// A deterministic generator (splitmix64).
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Self {
        Rng(seed)
    }
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

// ---------------------------------------------------------------------------------------------
// Kinds of places.

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub enum Kind {
    Int,
    Vec,
    Str,
    Opt,
    Strct,
    Float,
    /// `Option<S>`.
    OptS,
    /// `Option<Option<i64>>`.
    OptOpt,
    /// `Vec<S>`.
    VecS,
    /// The enum `E`.
    Enm,
    /// [`BAG_PRELUDE`]'s type.
    Bag,
}

impl Kind {
    /// The struct with a field of this kind, and the struct holding that one and a list of it
    /// (constructors `mk_<lowercase>`).
    fn holders(self) -> (&'static str, &'static str) {
        match self {
            Kind::Float => ("FH", "FW"),
            Kind::OptS => ("OH", "OW"),
            Kind::OptOpt => ("NH", "NW"),
            Kind::VecS => ("VH", "VW"),
            Kind::Enm => ("EH", "EW"),
            Kind::Bag => ("BH", "BW"),
            _ => ("S", "W"),
        }
    }
    pub fn ty(self) -> &'static str {
        match self {
            Kind::Int => "i64",
            Kind::Vec => "Vec<i64>",
            Kind::Str => "String",
            Kind::Opt => "Option<i64>",
            Kind::Strct => "S",
            Kind::Float => "f64",
            Kind::OptS => "Option<S>",
            Kind::OptOpt => "Option<Option<i64>>",
            Kind::VecS => "Vec<S>",
            Kind::Enm => "E",
            Kind::Bag => "Bag",
        }
    }
    /// The field of `S` of this kind.
    fn field(self) -> Option<&'static str> {
        match self {
            Kind::Int => Some("n"),
            Kind::Vec => Some("xs"),
            Kind::Str => Some("name"),
            Kind::Opt => Some("o"),
            Kind::Strct => None,
            Kind::Float => Some("f"),
            Kind::OptS => Some("os"),
            Kind::OptOpt => Some("oo"),
            Kind::VecS => Some("ss"),
            Kind::Enm => Some("e"),
            Kind::Bag => Some("b"),
        }
    }
    pub fn init(self, seed: i64) -> String {
        match self {
            Kind::Int => format!("{seed}"),
            Kind::Vec => format!("vec![3, 1, {seed}]"),
            Kind::Str => format!("String::from(\"ab{seed}\")"),
            Kind::Opt => format!("Some({seed})"),
            Kind::Strct => format!("mk_s({seed})"),
            Kind::Float => format!("{seed}.25"),
            Kind::OptS => format!("Some(mk_s({seed}))"),
            Kind::OptOpt => format!("Some(Some({seed}))"),
            Kind::VecS => format!("vec![mk_s({seed}), mk_s(6)]"),
            Kind::Enm => format!("E::D({seed}, vec![{seed}, 2])"),
            Kind::Bag => format!("mk_b({seed})"),
        }
    }
    pub fn apply(self) -> &'static str {
        match self {
            Kind::Int => "apply_int",
            Kind::Vec => "apply_vec",
            Kind::Str => "apply_str",
            Kind::Opt => "apply_opt",
            Kind::Strct => "apply_s",
            Kind::Float => "apply_f",
            Kind::OptS => "apply_os",
            Kind::OptOpt => "apply_oo",
            Kind::VecS => "apply_vs",
            Kind::Enm => "apply_e",
            Kind::Bag => "apply_b",
        }
    }
    /// An `i64` summary of a value `v` of this kind.
    pub fn metric(self, v: &str) -> String {
        match self {
            Kind::Int => v.to_string(),
            Kind::Vec | Kind::Str | Kind::VecS => format!("{v}.len() as i64"),
            Kind::Float => format!("({v} * 4.0) as i64"),
            Kind::OptS | Kind::OptOpt => format!("if {v}.is_some() {{ 1 }} else {{ 0 }}"),
            Kind::Enm => format!("if {v} == E::A {{ 1 }} else {{ 0 }}"),
            Kind::Opt => format!("{v}.unwrap_or(-1)"),
            Kind::Strct | Kind::Bag => format!("{v}.n"),
        }
    }
    fn copy(self) -> bool {
        matches!(self, Kind::Int | Kind::Opt | Kind::Float | Kind::OptOpt)
    }
}

// ---------------------------------------------------------------------------------------------
// Targets: what is borrowed.

pub const TARGETS: &[&str] = &[
    "local",
    "field",
    "nested",
    "vec_const",
    "vec_var",
    "vec_struct",
    "opt_payload",
    "tuple",
    "slice",
    "slice_from",
];

struct Root {
    name: &'static str,
    ty: String,
    copy: bool,
}

struct Tgt {
    decls: Vec<String>,
    roots: Vec<Root>,
    place: String,
    has_i: bool,
    /// Another part of the same root, disjoint from the place: an `i64` read of it, and a
    /// statement changing it.
    sib: Option<(String, String)>,
}

fn target_supports(t: &str, k: Kind) -> bool {
    !(t == "field" && k == Kind::Strct)
}

/// The target `t` holding a place of kind `k`. In a helper (`helper`), every root is a
/// `&mut` parameter, read as `(*name)`.
fn target(t: &str, k: Kind, helper: bool) -> Option<Tgt> {
    if !target_supports(t, k) {
        return None;
    }
    let rx = |n: &str| {
        if helper {
            format!("(*{n})")
        } else {
            n.to_string()
        }
    };
    let ty = k.ty();
    let (h, hw) = k.holders();
    let mk = format!("mk_{}", h.to_lowercase());
    let mkw = format!("let mut w = mk_{}();", hw.to_lowercase());
    let fld = |base: String| match k.field() {
        Some(f) => format!("{base}.{f}"),
        None => base,
    };
    let vec_decl = format!(
        "let mut vk: Vec<{ty}> = vec![{}, {}, {}];",
        k.init(1),
        k.init(2),
        k.init(3)
    );
    let vk_root = || Root {
        name: "vk",
        ty: format!("Vec<{ty}>"),
        copy: false,
    };
    let w_root = || Root {
        name: "w",
        ty: hw.into(),
        copy: false,
    };
    let tg = match t {
        "local" => Tgt {
            decls: vec![format!("let mut a: {ty} = {};", k.init(1))],
            roots: vec![Root {
                name: "a",
                ty: ty.into(),
                copy: k.copy(),
            }],
            place: rx("a"),
            has_i: false,
            sib: None,
        },
        "field" => Tgt {
            decls: vec![format!("let mut s = {mk}(1);")],
            roots: vec![Root {
                name: "s",
                ty: h.into(),
                copy: false,
            }],
            place: fld(rx("s")),
            has_i: false,
            sib: Some(if k == Kind::Int {
                (
                    format!("{}.xs.len() as i64", rx("s")),
                    format!("{}.xs.push(100);", rx("s")),
                )
            } else {
                (format!("{}.n", rx("s")), format!("{}.n += 100;", rx("s")))
            }),
        },
        "nested" => Tgt {
            decls: vec![mkw],
            roots: vec![w_root()],
            place: fld(format!("{}.s", rx("w"))),
            has_i: false,
            sib: Some((format!("{}.k", rx("w")), format!("{}.k += 100;", rx("w")))),
        },
        "vec_const" => Tgt {
            decls: vec![vec_decl],
            roots: vec![vk_root()],
            place: format!("{}[1]", rx("vk")),
            has_i: false,
            sib: None,
        },
        "vec_var" => Tgt {
            decls: vec![vec_decl, "let mut i: usize = 1;".into()],
            roots: vec![
                vk_root(),
                Root {
                    name: "i",
                    ty: "usize".into(),
                    copy: true,
                },
            ],
            place: format!("{}[{}]", rx("vk"), rx("i")),
            has_i: true,
            sib: Some((format!("{} as i64", rx("i")), format!("{} = 0;", rx("i")))),
        },
        "vec_struct" => Tgt {
            decls: vec![mkw],
            roots: vec![w_root()],
            place: fld(format!("{}.ss[1]", rx("w"))),
            has_i: false,
            sib: Some((format!("{}.k", rx("w")), format!("{}.k += 100;", rx("w")))),
        },
        "opt_payload" => Tgt {
            decls: vec![format!("let mut os: Option<{h}> = Some({mk}(4));")],
            roots: vec![Root {
                name: "os",
                ty: format!("Option<{h}>"),
                copy: false,
            }],
            place: match k.field() {
                Some(f) => format!("{}.as_mut().unwrap().{f}", rx("os")),
                None => format!("(*{}.as_mut().unwrap())", rx("os")),
            },
            has_i: false,
            sib: None,
        },
        "tuple" => Tgt {
            decls: vec![format!("let mut t: (i64, {h}) = (0, {mk}(5));")],
            roots: vec![Root {
                name: "t",
                ty: format!("(i64, {h})"),
                copy: false,
            }],
            place: match k {
                Kind::Int => format!("{}.0", rx("t")),
                _ => fld(format!("{}.1", rx("t"))),
            },
            has_i: false,
            sib: Some(if k == Kind::Int {
                (
                    format!("{}.1.n", rx("t")),
                    format!("{}.1.n += 100;", rx("t")),
                )
            } else {
                (format!("{}.0", rx("t")), format!("{}.0 += 100;", rx("t")))
            }),
        },
        "slice" => Tgt {
            decls: vec![vec_decl],
            roots: vec![vk_root()],
            place: format!("{}[1..3][0]", rx("vk")),
            has_i: false,
            sib: None,
        },
        "slice_from" => Tgt {
            decls: vec![vec_decl],
            roots: vec![vk_root()],
            place: format!("{}[1..][1]", rx("vk")),
            has_i: false,
            sib: None,
        },
        _ => unreachable!("target {t}"),
    };
    Some(tg)
}

// ---------------------------------------------------------------------------------------------
// Ops: what is done through the place. Tokens: `@p` the place, `@m` a method receiver for it,
// `@rf` a `&mut` to it (the reference itself when one is bound), `@EX` the extra counter,
// `@SIDE` a side effect on the index variable when there is one.

pub struct Op {
    pub kind: Kind,
    pub name: &'static str,
    pub text: &'static str,
}

pub const OPS: &[Op] = &[
    Op {
        kind: Kind::Int,
        name: "assign",
        text: "@p = 42;",
    },
    Op {
        kind: Kind::Int,
        name: "add",
        text: "@p += 5;",
    },
    Op {
        kind: Kind::Int,
        name: "read_write",
        text: "@p = @p * 3 + 1;",
    },
    Op {
        kind: Kind::Int,
        name: "side_rhs",
        text: "@p += { @SIDE@EX += 1; @EX * 10 };",
    },
    Op {
        kind: Kind::Int,
        name: "derive",
        text: "@EX += @p * 2;\n@p -= 1;",
    },
    Op {
        kind: Kind::Int,
        name: "helper",
        text: "bump(@rf);",
    },
    Op {
        kind: Kind::Int,
        name: "closure",
        text: "let mut g = |q: &mut i64| *q += 100;\ng(@rf);",
    },
    Op {
        kind: Kind::Int,
        name: "rebind",
        text: "let w2 = @rf;\n*w2 += 7;",
    },
    Op {
        kind: Kind::Int,
        name: "replace",
        text: "@EX += std::mem::replace(@rf, 9);",
    },
    Op {
        kind: Kind::Int,
        name: "swap",
        text: "let mut z = 77i64;\nstd::mem::swap(@rf, &mut z);\n@EX += z;",
    },
    Op {
        kind: Kind::Int,
        name: "take",
        text: "@EX += std::mem::take(@rf);",
    },
    Op {
        kind: Kind::Int,
        name: "reborrow",
        text: "let rr = &mut @p;\n*rr += 3;",
    },
    Op {
        kind: Kind::Int,
        name: "sibling",
        text: "@p += @SIB;",
    },
    Op {
        kind: Kind::Vec,
        name: "push",
        text: "@m.push(4);",
    },
    Op {
        kind: Kind::Vec,
        name: "clear",
        text: "@m.clear();",
    },
    Op {
        kind: Kind::Vec,
        name: "sort",
        text: "@m.sort();",
    },
    Op {
        kind: Kind::Vec,
        name: "insert",
        text: "@m.insert(0, 9);",
    },
    Op {
        kind: Kind::Vec,
        name: "index",
        text: "@m[0] += 10;",
    },
    Op {
        kind: Kind::Vec,
        name: "assign",
        text: "@p = vec![@EX, 8];",
    },
    Op {
        kind: Kind::Vec,
        name: "helper",
        text: "push9(@rf);",
    },
    Op {
        kind: Kind::Vec,
        name: "closure",
        text: "let mut g = |q: &mut Vec<i64>| q.push(100);\ng(@rf);",
    },
    Op {
        kind: Kind::Vec,
        name: "take",
        text: "let tk = std::mem::take(@rf);\n@EX += tk.len() as i64;",
    },
    Op {
        kind: Kind::Vec,
        name: "retain",
        text: "@m.retain(|e| *e != 1);",
    },
    Op {
        kind: Kind::Vec,
        name: "derive",
        text: "@EX += @m.len() as i64;\n@m.push(@EX);",
    },
    Op {
        kind: Kind::Vec,
        name: "rebind",
        text: "let w2 = @rf;\nw2.push(7);",
    },
    Op {
        kind: Kind::Vec,
        name: "sibling",
        text: "@m.push(@SIB);",
    },
    Op {
        kind: Kind::Str,
        name: "push_str",
        text: "@m.push_str(\"xy\");",
    },
    Op {
        kind: Kind::Str,
        name: "clear",
        text: "@m.clear();",
    },
    Op {
        kind: Kind::Str,
        name: "insert",
        text: "@m.insert(0, 'z');",
    },
    Op {
        kind: Kind::Str,
        name: "add",
        text: "@p += \"!\";",
    },
    Op {
        kind: Kind::Str,
        name: "assign",
        text: "@p = format!(\"n{}\", @EX);",
    },
    Op {
        kind: Kind::Str,
        name: "helper",
        text: "exclaim(@rf);",
    },
    Op {
        kind: Kind::Str,
        name: "replace",
        text: "let old = std::mem::replace(@rf, String::from(\"new\"));\n@EX += old.len() as i64;",
    },
    Op {
        kind: Kind::Str,
        name: "side_rhs",
        text: "@p += &{ @SIDE@EX += 1; format!(\"{}\", @EX) };",
    },
    Op {
        kind: Kind::Str,
        name: "rebind",
        text: "let w2 = @rf;\nw2.push('7');",
    },
    Op {
        kind: Kind::Str,
        name: "sibling",
        text: "@m.push_str(&format!(\"{}\", @SIB));",
    },
    Op {
        kind: Kind::Opt,
        name: "none",
        text: "@p = None;",
    },
    Op {
        kind: Kind::Opt,
        name: "some",
        text: "@p = Some(9);",
    },
    Op {
        kind: Kind::Opt,
        name: "map",
        text: "@p = (@p).map(|v| v * 2);",
    },
    Op {
        kind: Kind::Opt,
        name: "inner",
        text: "if let Some(q) = @m.as_mut() { *q += 1; }",
    },
    Op {
        kind: Kind::Opt,
        name: "helper",
        text: "bump_opt(@rf);",
    },
    Op {
        kind: Kind::Opt,
        name: "if_let",
        text: "if let Some(v) = @rf { *v += 3; }",
    },
    Op {
        kind: Kind::Strct,
        name: "assign",
        text: "@p = mk_s(9);",
    },
    Op {
        kind: Kind::Strct,
        name: "field",
        text: "@m.n += 1;",
    },
    Op {
        kind: Kind::Strct,
        name: "push",
        text: "@m.xs.push(5);",
    },
    Op {
        kind: Kind::Strct,
        name: "method",
        text: "@m.inc();",
    },
    Op {
        kind: Kind::Strct,
        name: "helper",
        text: "bump_s(@rf);",
    },
    Op {
        kind: Kind::Strct,
        name: "take",
        text: "let tk = std::mem::take(@rf);\n@EX += tk.n;",
    },
    Op {
        kind: Kind::Strct,
        name: "inner",
        text: "if let Some(q) = &mut @m.o { *q += 1; }",
    },
    Op {
        kind: Kind::Strct,
        name: "rebind",
        text: "let w2 = @rf;\nw2.name.push('w');",
    },
    Op {
        kind: Kind::Vec,
        name: "elem_helper",
        text: "bump(@m.last_mut().unwrap());",
    },
    Op {
        kind: Kind::Vec,
        name: "elem_assign",
        text: "*@m.get_mut(0).unwrap() += 20;",
    },
    Op {
        kind: Kind::Vec,
        name: "from_slice",
        text: "for q in &mut @m[1..] { *q += 30; }",
    },
    Op {
        kind: Kind::Vec,
        name: "to_slice",
        text: "@EX += @m[..2].iter().sum::<i64>();\nif let Some(q) = @m[1..].first_mut() { *q += @EX; }",
    },
    Op {
        kind: Kind::Vec,
        name: "slice_helper",
        text: "bump(&mut @m[1..][0]);",
    },
    Op {
        kind: Kind::Opt,
        name: "take",
        text: "let tk = @m.take();\n@EX += tk.unwrap_or(-1);",
    },
    Op {
        kind: Kind::Opt,
        name: "replace",
        text: "let tk = @m.replace(6);\n@EX += tk.unwrap_or(-1);",
    },
    Op {
        kind: Kind::Opt,
        name: "insert",
        text: "let q = @m.insert(8);\n*q += 1;",
    },
    Op {
        kind: Kind::Opt,
        name: "get_or_insert",
        text: "*@m.get_or_insert(5) += 1;",
    },
    Op {
        kind: Kind::Opt,
        name: "refill",
        text: "@m.take();\n*@m.get_or_insert_with(|| 30) += 1;",
    },
    Op {
        kind: Kind::Opt,
        name: "filled_helper",
        text: "bump(@m.get_or_insert(5));",
    },
    Op {
        kind: Kind::Strct,
        name: "method_ret",
        text: "@EX += @m.grow(2);",
    },
    Op {
        kind: Kind::Strct,
        name: "method_opt",
        text: "@m.stash();\n@m.stash();",
    },
    Op {
        kind: Kind::Strct,
        name: "field_take",
        text: "let tk = @m.o.take();\n@EX += tk.unwrap_or(-1);\n@m.o.get_or_insert(3);",
    },
    Op { kind: Kind::Strct, name: "call_combo", text: "@EX += @m.combo();" },
    Op { kind: Kind::Strct, name: "call_absorb", text: "let mut other = mk_s(20);\n@m.absorb(&mut other);\n@EX += other.n;" },
    Op { kind: Kind::Strct, name: "call_feed", text: "@EX += @m.feed(&mut @EX);" },
    Op { kind: Kind::Strct, name: "call_feed_local", text: "let mut z = 3i64;\nlet g = @m.feed(&mut z);\n@EX += g * 2 + z;" },
    Op { kind: Kind::Strct, name: "call_try", text: "@EX += @m.try_grow().unwrap_or(-7);\n@EX += @m.try_grow().unwrap_or(-7);" },
    Op { kind: Kind::Strct, name: "call_ref_self", text: "@EX += @m.total();\nlet pk = @m.peek();\n@EX += pk.n;" },
    Op { kind: Kind::Strct, name: "call_by_self", text: "let bs = @m.clone().bumped();\n@EX += bs.n + @m.clone().into_n();" },
    Op { kind: Kind::Strct, name: "call_assoc", text: "S::touch(@rf, 4);" },
    Op { kind: Kind::Strct, name: "call_ufcs", text: "S::inc(@rf);" },
    Op { kind: Kind::Strct, name: "call_make", text: "@p = S::make(@m.n + 1);" },
    Op { kind: Kind::Strct, name: "call_arg_self", text: "let k = @m.n;\n@EX += @m.grow(k * 2);" },
    Op { kind: Kind::Strct, name: "call_grow_nested", text: "let g = @m.grow(1) + @m.grow(2) * 10;\n@EX += g;" },
    Op { kind: Kind::Float, name: "assign", text: "@p = 2.5;" },
    Op { kind: Kind::Float, name: "add", text: "@p += 0.5;" },
    Op { kind: Kind::Float, name: "mul", text: "@p *= -1.5;" },
    Op { kind: Kind::Float, name: "compare", text: "if @p > 1.5 { @p -= 1.0; } else { @p = 10.0; }" },
    Op { kind: Kind::Float, name: "method", text: "@p = (@p).max(2.0) / 4.0;" },
    Op { kind: Kind::Float, name: "helper", text: "bump_f(@rf);" },
    Op { kind: Kind::Float, name: "closure", text: "let mut g = |q: &mut f64| *q *= 3.0;\ng(@rf);" },
    Op { kind: Kind::Float, name: "rebind", text: "let w2 = @rf;\n*w2 -= 0.75;" },
    Op { kind: Kind::Float, name: "swap", text: "let mut z = 7.5f64;\nstd::mem::swap(@rf, &mut z);\n@EX += z as i64;" },
    Op { kind: Kind::Float, name: "take", text: "@EX += (std::mem::take(@rf) * 4.0) as i64;" },
    Op { kind: Kind::OptS, name: "none", text: "@p = None;" },
    Op { kind: Kind::OptS, name: "if_let", text: "if let Some(v) = @rf { v.n += 3; v.xs.push(4); }" },
    Op { kind: Kind::OptS, name: "method", text: "@m.as_mut().unwrap().inc();" },
    Op { kind: Kind::OptS, name: "fill", text: "@p = None;\n@m.get_or_insert_with(|| mk_s(8)).n += 1;" },
    Op { kind: Kind::OptS, name: "insert", text: "@m.insert(mk_s(3)).name.push('i');" },
    Op { kind: Kind::OptS, name: "take", text: "if let Some(v) = @m.take() { @EX += v.n; }" },
    Op { kind: Kind::OptS, name: "fields", text: "if let Some(S { n, xs, .. }) = @rf { *n += 1; xs.push(*n); }" },
    Op { kind: Kind::OptS, name: "inner_opt", text: "if let Some(S { o: Some(k), .. }) = @rf { *k += 1; }" },
    Op { kind: Kind::OptOpt, name: "none", text: "@p = None;" },
    Op { kind: Kind::OptOpt, name: "inner", text: "if let Some(Some(v)) = @rf { *v += 3; }" },
    Op { kind: Kind::OptOpt, name: "clear_inner", text: "if let Some(q) = @rf { *q = None; }" },
    Op { kind: Kind::OptOpt, name: "take_inner", text: "if let Some(q) = @rf { @EX += q.take().unwrap_or(-1); }" },
    Op { kind: Kind::OptOpt, name: "match", text: "match @rf { Some(None) => { @EX += 1; } Some(q) => { *q = Some(77); } None => {} }" },
    Op { kind: Kind::VecS, name: "push", text: "@m.push(mk_s(7));" },
    Op { kind: Kind::VecS, name: "elem", text: "@m[0].n += 1;" },
    Op { kind: Kind::VecS, name: "elem_method", text: "@EX += @m[1].grow(4);" },
    Op { kind: Kind::VecS, name: "each", text: "for e in @m.iter_mut() { e.n += 1; e.xs.clear(); }" },
    Op { kind: Kind::VecS, name: "retain", text: "@m.retain(|e| e.n > 1);" },
    Op { kind: Kind::VecS, name: "sort", text: "@m.sort_by(|a, b| b.n.cmp(&a.n));" },
    Op { kind: Kind::VecS, name: "swap", text: "@m.swap(0, 1);" },
    Op { kind: Kind::VecS, name: "drain_pop", text: "while let Some(t) = @m.pop() { @EX += t.n; }" },
    Op { kind: Kind::VecS, name: "last", text: "if let Some(S { name, .. }) = @m.last_mut() { name.push('l'); }" },
    Op { kind: Kind::VecS, name: "absorb", text: "let mut a = @m.remove(0);\na.absorb(&mut @m[0]);\n@m.push(a);" },
    Op { kind: Kind::Enm, name: "assign", text: "@p = E::A;" },
    Op { kind: Kind::Enm, name: "inner", text: "if let E::D(k, v) = @rf { *k += 1; v.push(*k); }" },
    Op { kind: Kind::Enm, name: "match", text: "match @rf { E::D(k, _) => { *k += 5; } E::B(k) => { *k += 1; } _ => {} }" },
    Op { kind: Kind::Enm, name: "switch", text: "if let E::D(k, _) = &@p { let k = *k; @p = E::C { v: vec![k] }; }" },
    Op { kind: Kind::Vec, name: "len_pop", text: "while @m.len() > 1 { @EX += @m.pop().unwrap_or(0); }" },
    Op { kind: Kind::Vec, name: "extend", text: "@m.extend(vec![6, 5]);\n@m.dedup();" },
    Op { kind: Kind::Vec, name: "truncate", text: "@m.truncate(1);\n@m.insert(1, 4);" },
    Op { kind: Kind::Vec, name: "remove", text: "@EX += @m.remove(0) * 10;" },
    Op { kind: Kind::Vec, name: "swap_elems", text: "@m.swap(0, 1);\n@m.reverse();" },
    Op { kind: Kind::Vec, name: "slice_pat", text: "if let [a, .., z] = &mut @m[..] { *a += 1; *z += 2; }" },
    Op { kind: Kind::Str, name: "pop", text: "let c = @m.pop();\nif c.is_some() { @EX += 1; }" },
    Op { kind: Kind::Str, name: "compare", text: "if @m.as_str() > \"ab\" { @m.push('>'); } else { @m.clear(); }" },
    Op { kind: Kind::Str, name: "truncate", text: "@m.truncate(1);\n@m.insert_str(0, \"<<\");" },
    Op { kind: Kind::Bag, name: "insert", text: "@EX += @m.insert(4);" },
    Op { kind: Kind::Bag, name: "get_or_insert", text: "@EX += @m.get_or_insert(6);" },
    Op { kind: Kind::Bag, name: "take", text: "@EX += @m.take();" },
    Op { kind: Kind::Bag, name: "replace", text: "@EX += @m.replace(12);" },
    Op { kind: Kind::Bag, name: "push", text: "@m.push(3);" },
    Op { kind: Kind::Bag, name: "pop", text: "@EX += @m.pop();" },
    Op { kind: Kind::Bag, name: "clear", text: "@m.clear();" },
    Op { kind: Kind::Bag, name: "sort", text: "@m.sort();" },
    Op { kind: Kind::Bag, name: "len", text: "@EX += @m.len();" },
    Op { kind: Kind::Bag, name: "swap", text: "@m.swap(0, 1);" },
    Op { kind: Kind::Bag, name: "remove", text: "@EX += @m.remove(1);" },
    Op { kind: Kind::Bag, name: "retain", text: "@m.retain(5);" },
    Op { kind: Kind::Bag, name: "first_map", text: "@EX += @m.first() + @m.map(3);" },
    Op { kind: Kind::Bag, name: "unwrap", text: "@EX += @m.clone().unwrap();" },
    Op { kind: Kind::Bag, name: "inner_push", text: "@m.items.push(1);\n@m.items.insert(0, 2);" },
    Op {
        kind: Kind::Strct,
        name: "call_typed_self",
        text: "@EX += @m.tick();",
    },
    Op {
        kind: Kind::Bag,
        name: "chain",
        text: "@EX += @m.chain(2);",
    },
    Op {
        kind: Kind::Bag,
        name: "count",
        text: "@EX += @m.count();",
    },
    Op {
        kind: Kind::Bag,
        name: "get",
        text: "@EX += @m.get(2);",
    },
    Op {
        kind: Kind::Bag,
        name: "last",
        text: "@EX += @m.last();",
    },
    Op {
        kind: Kind::Bag,
        name: "iter",
        text: "@EX += @m.iter();",
    },
    Op {
        kind: Kind::Bag,
        name: "update",
        text: "@m.update(2);",
    },
];

pub struct Access {
    p: String,
    m: String,
    rf: String,
}

impl Access {
    pub fn direct(place: &str) -> Self {
        Access {
            p: place.into(),
            m: place.into(),
            rf: format!("&mut {place}"),
        }
    }
    pub fn reference(r: &str) -> Self {
        Access {
            p: format!("*{r}"),
            m: r.into(),
            rf: r.into(),
        }
    }
}

pub fn op_text(op: &Op, a: &Access, side: &str, sib: &str) -> String {
    op.text
        .replace("@SIDE", side)
        .replace("@SIB", sib)
        .replace("@rf", &a.rf)
        .replace("@p", &a.p)
        .replace("@m", &a.m)
}

// ---------------------------------------------------------------------------------------------
// Binders: how the `&mut` is bound.

pub const BINDERS: &[&str] = &[
    "direct",
    "let_ref",
    "outside",
    "rebind",
    "fn_param",
    "fn_param2",
    "closure_typed",
    "closure_apply",
    "closure_untyped",
    "for_iter_mut",
    "for_mut_ref",
    "for_enumerate",
    "for_slice",
    "get_mut",
    "first_mut",
    "last_mut",
    "unwrap_get_mut",
    "if_let_some",
    "as_mut",
    "ref_mut",
    "match_opt",
    "match_struct",
    "let_ref_mut_struct",
    "for_from",
    "slice_last_mut",
    "get_or_insert",
    "while_let_last",
    "while_let_opt",
    "while_let_get",
    "let_else_get",
    "let_else_opt",
    "let_else_as_mut",
    "some_some",
    "some_struct",
    "some_struct_ref_mut",
    "slice_pat_first",
    "slice_pat_last",
    "match_slice",
    "enum_int",
    "enum_vec",
    "nested_struct",
    "for_struct",
    "for_struct_ref",
    "for_struct_enum",
];

/// Whether `k` is the kind of a field of `S`.
fn s_field(k: Kind) -> bool {
    matches!(k, Kind::Int | Kind::Vec | Kind::Str | Kind::Opt)
}

/// The list kind whose elements are `k`.
fn elem_of(k: Kind) -> Option<Kind> {
    match k {
        Kind::Int => Some(Kind::Vec),
        Kind::Strct => Some(Kind::VecS),
        _ => None,
    }
}

/// The kind of place binder `b` needs for an op on `out`.
fn binder_in(b: &str, out: Kind) -> Option<Kind> {
    match b {
        "direct" | "let_ref" | "outside" | "rebind" | "fn_param" | "fn_param2"
        | "closure_typed" | "closure_apply" | "closure_untyped" => Some(out),
        "for_iter_mut" | "for_mut_ref" | "for_enumerate" | "for_slice" | "get_mut"
        | "first_mut" | "last_mut" | "unwrap_get_mut" | "for_from" | "slice_last_mut" => {
            elem_of(out)
        }
        "while_let_last" | "while_let_get" | "let_else_get" | "slice_pat_first"
        | "slice_pat_last" | "match_slice" => elem_of(out),
        "if_let_some" | "as_mut" | "ref_mut" | "match_opt" | "while_let_opt" | "let_else_opt"
        | "let_else_as_mut" => match out {
            Kind::Int => Some(Kind::Opt),
            Kind::Opt => Some(Kind::OptOpt),
            Kind::Strct => Some(Kind::OptS),
            _ => None,
        },
        "get_or_insert" => (out == Kind::Int).then_some(Kind::Opt),
        "some_some" => (out == Kind::Int).then_some(Kind::OptOpt),
        "some_struct" | "some_struct_ref_mut" => s_field(out).then_some(Kind::OptS),
        "nested_struct" | "for_struct" | "for_struct_ref" | "for_struct_enum" => {
            s_field(out).then_some(Kind::VecS)
        }
        "enum_int" => (out == Kind::Int).then_some(Kind::Enm),
        "enum_vec" => (out == Kind::Vec).then_some(Kind::Enm),
        "match_struct" | "let_ref_mut_struct" => s_field(out).then_some(Kind::Strct),
        _ => unreachable!("binder {b}"),
    }
}

/// Where a binder puts its hole.
#[derive(PartialEq, Clone, Copy)]
enum Scope {
    /// In the statement's own scope: exits wrap the binder statement.
    Same,
    /// The `&mut` is made before the context; the hole is the statement.
    Outside,
    /// In a helper `fn` (roots out of scope, the counter a `&mut` parameter).
    Fn,
    /// In a closure (labels and `return` do not cross it).
    Closure,
}

fn binder_scope(b: &str) -> Scope {
    match b {
        "outside" => Scope::Outside,
        "fn_param" | "fn_param2" => Scope::Fn,
        "closure_typed" | "closure_apply" | "closure_untyped" => Scope::Closure,
        _ => Scope::Same,
    }
}

struct Bound {
    /// The statement with `@HOLE`, or, for `Outside`, the `let` made before the context.
    text: String,
    items: Vec<String>,
    access: Access,
    /// The name the binder binds (what a shadowing interference reuses).
    name: String,
}

fn bind(
    b: &str,
    place: &str,
    (in_kind, out): (Kind, Kind),
    id: &str,
    root: &str,
    ret: &str,
) -> Bound {
    let ty_in = in_kind.ty();
    let r = Access::reference("r");
    let fld = out.field().unwrap_or("n");
    let mut items = Vec::new();
    let text = match b {
        "direct" => {
            return Bound {
                text: "@HOLE".into(),
                items,
                access: Access::direct(place),
                name: root.into(),
            }
        }
        "let_ref" => format!("let r = &mut {place};\n@HOLE"),
        "outside" => format!("let r = &mut {place};"),
        "rebind" => format!("let r0 = &mut {place};\nlet r = r0;\n@HOLE"),
        "fn_param" => {
            items.push(format!(
                "fn hb_{id}(r: &mut {ty_in}, ex: &mut i64) {{\n@HOLE\n}}"
            ));
            format!("hb_{id}(&mut {place}, &mut @EX);")
        }
        "fn_param2" => {
            items.push(format!(
                "fn hb_{id}(r: &mut {ty_in}, ex: &mut i64) {{ hb2_{id}(r, ex); }}"
            ));
            items.push(format!(
                "fn hb2_{id}(r: &mut {ty_in}, ex: &mut i64) {{\n@HOLE\n}}"
            ));
            format!("hb_{id}(&mut {place}, &mut @EX);")
        }
        "closure_typed" => {
            format!("let mut f = |r: &mut {ty_in}| {{\n@HOLE\n}};\nf(&mut {place});")
        }
        "closure_apply" => format!("{}(&mut {place}, |r| {{\n@HOLE\n}});", in_kind.apply()),
        "closure_untyped" => format!("let mut f = |r| {{\n@HOLE\n}};\nf(&mut {place});"),
        "for_iter_mut" => format!("for r in {place}.iter_mut() {{\n@HOLE\n}}"),
        "for_mut_ref" => format!("for r in &mut {place} {{\n@HOLE\n}}"),
        "for_enumerate" => {
            format!("for (j, r) in {place}.iter_mut().enumerate() {{\nif j == 1 {{\n@HOLE\n}}\n}}")
        }
        "for_slice" => format!("for r in &mut {place}[0..2] {{\n@HOLE\n}}"),
        "for_from" => format!("for r in {place}[1..].iter_mut() {{\n@HOLE\n}}"),
        "slice_last_mut" => {
            format!("if let Some(r) = {place}[..2].last_mut() {{\n@HOLE\n}}")
        }
        "get_or_insert" => format!("let r = {place}.get_or_insert(2);\n@HOLE"),
        "get_mut" => format!("if let Some(r) = {place}.get_mut(1) {{\n@HOLE\n}}"),
        "first_mut" => format!("if let Some(r) = {place}.first_mut() {{\n@HOLE\n}}"),
        "last_mut" => format!("if let Some(r) = {place}.last_mut() {{\n@HOLE\n}}"),
        "unwrap_get_mut" => format!("let r = {place}.get_mut(0).unwrap();\n@HOLE"),
        "if_let_some" => format!("if let Some(r) = &mut {place} {{\n@HOLE\n}}"),
        "as_mut" => format!("if let Some(r) = {place}.as_mut() {{\n@HOLE\n}}"),
        "ref_mut" => format!("if let Some(ref mut r) = {place} {{\n@HOLE\n}}"),
        "match_opt" => format!("match &mut {place} {{\nSome(r) => {{\n@HOLE\n}}\nNone => {{}}\n}}"),
        "match_struct" => {
            format!("match &mut {place} {{\nS {{ {fld}: r, .. }} => {{\n@HOLE\n}}\n}}")
        }
        // The `while let` loops stop by themselves after two rounds.
        "while_let_last" => format!(
            "let mut lim = 0;\nwhile let Some(r) = {place}.last_mut() {{\nlim += 1;\nif lim > 2 {{ break; }}\n@HOLE\n}}"
        ),
        "while_let_opt" => format!(
            "let mut lim = 0;\nwhile let Some(r) = &mut {place} {{\nlim += 1;\nif lim > 2 {{ break; }}\n@HOLE\n}}"
        ),
        "while_let_get" => format!(
            "let mut j = 0;\nwhile let Some(r) = {place}.get_mut(j) {{\nj += 1;\n@HOLE\n}}"
        ),
        "let_else_get" => format!("let Some(r) = {place}.get_mut(1) else {{ {ret} }};\n@HOLE"),
        "let_else_opt" => format!("let Some(r) = &mut {place} else {{ {ret} }};\n@HOLE"),
        "let_else_as_mut" => format!("let Some(r) = {place}.as_mut() else {{ {ret} }};\n@HOLE"),
        "some_some" => format!("if let Some(Some(r)) = &mut {place} {{\n@HOLE\n}}"),
        "some_struct" => {
            format!("if let Some(S {{ {fld}: r, .. }}) = &mut {place} {{\n@HOLE\n}}")
        }
        "some_struct_ref_mut" => {
            format!("if let Some(S {{ {fld}: ref mut r, .. }}) = {place} {{\n@HOLE\n}}")
        }
        "slice_pat_first" => format!("if let [r, ..] = &mut {place}[..] {{\n@HOLE\n}}"),
        "slice_pat_last" => format!("if let [_, .., r] = &mut {place}[..] {{\n@HOLE\n}}"),
        "match_slice" => {
            format!("match &mut {place}[..] {{\n[] => {{}}\n[_, r, ..] => {{\n@HOLE\n}}\n[_] => {{}}\n}}")
        }
        "nested_struct" => {
            format!("if let [S {{ {fld}: r, .. }}, ..] = &mut {place}[..] {{\n@HOLE\n}}")
        }
        "for_struct" => {
            format!("for S {{ {fld}: r, .. }} in {place}.iter_mut() {{\n@HOLE\n}}")
        }
        "for_struct_ref" => {
            format!("for S {{ {fld}: r, .. }} in &mut {place} {{\n@HOLE\n}}")
        }
        "for_struct_enum" => format!(
            "for (j, S {{ {fld}: r, .. }}) in {place}.iter_mut().enumerate() {{\nif j == 1 {{\n@HOLE\n}}\n}}"
        ),
        "enum_int" => format!("if let E::D(r, _) = &mut {place} {{\n@HOLE\n}}"),
        "enum_vec" => {
            format!("match &mut {place} {{\nE::D(_, r) => {{\n@HOLE\n}}\n_ => {{}}\n}}")
        }
        "let_ref_mut_struct" => format!("let S {{ {fld}: ref mut r, .. }} = {place};\n@HOLE"),
        _ => unreachable!("binder {b}"),
    };
    Bound {
        text,
        items,
        access: r,
        name: "r".into(),
    }
}

// ---------------------------------------------------------------------------------------------
// Contexts: where it happens.

pub const CONTEXTS: &[&str] = &[
    "straight",
    "closure_once",
    "closure_twice",
    "move_twice",
    "for_each",
    "map",
    "retain",
    "sort_by",
    "two_deep",
    "nested_loop",
    "while_loop",
    "helper2",
    "closure_sib",
    "move_sib",
];

// ---------------------------------------------------------------------------------------------
// Exits: how control leaves right after the op.

pub const EXITS: &[&str] = &[
    "fall",
    "break",
    "continue",
    "return",
    "question",
    "break_label",
    "continue_label",
    "break_value",
    "break_block",
];

/// The hole's content for `exit` around `body` (`ret` is the scope's `return` statement).
fn exit_hole(exit: &str, pre: &str, op: &str, post: &str, ret: &str) -> String {
    let core = format!("{pre}{op}\n{post}");
    match exit {
        "fall" | "question_noop" => core,
        "break" => format!("{core}break;"),
        "continue" => format!("{core}continue;"),
        "return" => format!("{core}{ret}"),
        "question" => format!("{core}None::<i64>?;"),
        "break_label" => format!("{core}break 'o;"),
        "continue_label" => format!("{core}continue 'o;"),
        "break_value" => format!("{core}break 'o 7;"),
        "break_block" => format!("{pre}break 'o {{\n{op}\n{post}7\n}};"),
        _ => unreachable!("exit {exit}"),
    }
}

/// The statement for `exit` around `inner` (which holds the hole).
fn exit_wrap(exit: &str, inner: &str) -> String {
    match exit {
        "fall" | "return" => inner.into(),
        "break" => format!("loop {{\n{inner}\nbreak;\n}}"),
        "continue" => format!("for _k in 0..2 {{\n{inner}\n}}"),
        "question" => {
            format!("let _q = (|| -> Option<()> {{\n{inner}\nSome(())\n}})();")
        }
        "break_label" => format!("'o: for _k in 0..2 {{\n{inner}\n}}"),
        "continue_label" => format!("'o: for _k in 0..2 {{\n{inner}\n@EX += 1000;\n}}"),
        "break_value" | "break_block" => {
            format!("let bv = 'o: loop {{\n{inner}\nbreak 'o 0;\n}};\n@EX += bv;")
        }
        _ => unreachable!("exit {exit}"),
    }
}

// ---------------------------------------------------------------------------------------------
// Interference.

pub const INTERFERENCES: &[&str] = &[
    "none",
    "shadow_root",
    "shadow_after",
    "shadow_pattern",
    "shadow_closure_param",
    "shadow_loop_var",
    "copy_before",
    "copy_after",
    "value_call",
];

// ---------------------------------------------------------------------------------------------
// The `&mut` half.

/// Indices into [`TARGETS`], [`BINDERS`], [`OPS`], [`CONTEXTS`], [`EXITS`], [`INTERFERENCES`].
#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
///
/// The flag builds the case over [`BAG_PRELUDE`] too: builtin methods must keep their meaning
/// when a guest type declares methods of the same names.
pub struct MutCombo(pub [usize; 6], pub bool);

pub const MUT_DIMS: [&str; 6] = ["target", "binder", "op", "ctx", "exit", "intf"];
pub const MUT_SIZES: [usize; 6] = [
    TARGETS.len(),
    BINDERS.len(),
    OPS.len(),
    CONTEXTS.len(),
    EXITS.len(),
    INTERFERENCES.len(),
];

impl MutCombo {
    pub fn desc(&self) -> String {
        let [t, b, o, c, e, i] = self.0;
        let op = &OPS[o];
        let bag = if self.1 { " bag" } else { "" };
        format!(
            "mut target={} binder={} op={:?}.{} ctx={} exit={} intf={}{bag}",
            TARGETS[t], BINDERS[b], op.kind, op.name, CONTEXTS[c], EXITS[e], INTERFERENCES[i]
        )
    }

    /// Whether the combination is worth generating (rustc decides the rest).
    pub fn valid(&self) -> bool {
        let [t, b, o, c, e, i] = self.0;
        partial_ok(Some(t), Some(b), Some(o), Some(c), Some(e), Some(i))
    }
}

/// The generator-level constraints, on the dimensions already chosen.
fn partial_ok(
    t: Option<usize>,
    b: Option<usize>,
    o: Option<usize>,
    c: Option<usize>,
    _e: Option<usize>,
    i: Option<usize>,
) -> bool {
    if let (Some(b), Some(o)) = (b, o) {
        let Some(k) = binder_in(BINDERS[b], OPS[o].kind) else {
            return false;
        };
        if let Some(t) = t {
            if !target_supports(TARGETS[t], k) {
                return false;
            }
        }
    }
    if let (Some(t), Some(b), None) = (t, b, o) {
        // Some op must fit.
        if !OPS.iter().any(|op| {
            binder_in(BINDERS[b], op.kind).is_some_and(|k| target_supports(TARGETS[t], k))
        }) {
            return false;
        }
    }
    if let (Some(b), Some(c)) = (b, c) {
        if CONTEXTS[c] == "helper2" && BINDERS[b] == "outside" {
            return false;
        }
    }
    if let Some(i) = i {
        if INTERFERENCES[i] == "shadow_root" {
            if let Some(b) = b {
                if matches!(binder_scope(BINDERS[b]), Scope::Fn) {
                    return false;
                }
            }
            if let Some(c) = c {
                if CONTEXTS[c] == "helper2" {
                    return false;
                }
            }
        }
    }
    true
}

/// The source of a `&mut` case.
pub fn build_mut(c: &MutCombo) -> Case {
    let desc = c.desc();
    let id = case_id(&desc);
    let [t, b, o, cx, e, it] = c.0;
    let (t, b, op, cx, exit, intf) = (
        TARGETS[t],
        BINDERS[b],
        &OPS[o],
        CONTEXTS[cx],
        EXITS[e],
        INTERFERENCES[it],
    );
    let out = op.kind;
    let in_kind = binder_in(b, out).expect("valid combo");
    let helper = cx == "helper2";
    let tg = target(t, in_kind, helper).expect("valid combo");
    let local = target(t, in_kind, false).expect("valid combo");
    let main_root = tg.roots[0].name;
    let scope = binder_scope(b);

    // What the closure contexts return early with, and what a move closure prints.
    let place_ref = format!("&{}", tg.place);
    let all_roots: Vec<&str> = tg.roots.iter().map(|r| r.name).collect();
    let root_list = |names: &[&str], ex: &str| {
        let mut v: Vec<String> = names
            .iter()
            .map(|n| {
                if helper {
                    format!("(*{n})")
                } else {
                    (*n).to_string()
                }
            })
            .collect();
        v.push(ex.into());
        format!("({},)", v.join(", "))
    };
    // A move closure of the sibling context prints only its place, so it captures that path
    // alone and the sibling stays with the function (edition 2021 disjoint captures).
    let move_inner: Vec<&str> = if scope == Scope::Outside {
        Vec::new()
    } else if cx == "move_sib" {
        vec![place_ref.as_str()]
    } else {
        all_roots.clone()
    };
    let ctx_ret = match cx {
        "straight" | "nested_loop" | "while_loop" => {
            format!(
                "return format!(\"ret {{:?}}\", {});",
                root_list(&all_roots, "@EX")
            )
        }
        "move_twice" | "move_sib" => {
            format!(
                "return format!(\"{{:?}}\", {});",
                root_list(&move_inner, "@EX")
            )
        }
        "map" => "return k;".into(),
        "retain" => "return true;".into(),
        "sort_by" => "return x.cmp(y);".into(),
        _ => "return;".into(),
    };
    let ret = match scope {
        Scope::Fn | Scope::Closure => "return;".to_string(),
        _ => ctx_ret,
    };

    let else_ret = if exit == "question" {
        "return None;"
    } else {
        ret.as_str()
    };
    let bound = bind(b, &tg.place, (in_kind, out), &id, main_root, else_ret);
    let mut items = bound.items.clone();

    // The hole: interference before and after the op, the op, the exit.
    let side = if tg.has_i && scope != Scope::Fn {
        format!("{} += 1; ", if helper { "(*i)" } else { "i" })
    } else {
        String::new()
    };
    let sib_read = match (&tg.sib, scope) {
        (Some((r, _)), Scope::Same | Scope::Outside | Scope::Closure) => r.clone(),
        _ => "0".to_string(),
    };
    let opx = op_text(op, &bound.access, &side, &sib_read);
    let name = &bound.name;
    let mut pre = String::new();
    let mut post = String::new();
    match intf {
        "shadow_root" => {
            pre = format!("{}\n", local.decls[0]);
        }
        "shadow_after" => {
            post = format!("let {name} = 100i64;\nif {name} > 0 {{ @EX += {name}; }}\n")
        }
        "shadow_pattern" => {
            post = format!("if let Some({name}) = Some(3i64) {{ @EX += {name}; }}\n")
        }
        "shadow_closure_param" => {
            post = format!("let shf = |{name}: i64| {name} * 2;\n@EX += shf(4);\n")
        }
        "shadow_loop_var" => post = format!("for {name} in 0..2i64 {{ @EX += {name}; }}\n"),
        "value_call" => {
            let q = Access::direct("q");
            let body = op_text(op, &q, "", "0").replace("@EX", "(*ex)");
            let ty = out.ty();
            items.push(format!(
                "fn hv_{id}(mut q: {ty}, ex: &mut i64) -> {ty} {{\n{body}\nq\n}}"
            ));
            pre = format!(
                "let vq = hv_{id}(({}).clone(), &mut @EX);\n@EX += {};\n",
                bound.access.p,
                out.metric("vq")
            );
        }
        _ => {}
    }
    let hole = exit_hole(exit, &pre, &opx, &post, &ret);

    // The statement the context runs, and what is made before it.
    let mut before_ctx = String::new();
    let stmt = match scope {
        Scope::Same => exit_wrap(exit, &bound.text.replace("@HOLE", &hole)),
        Scope::Outside => {
            before_ctx = bound.text.clone();
            exit_wrap(exit, &hole)
        }
        Scope::Fn => {
            let wrapped = exit_wrap(exit, &hole).replace("@EX", "(*ex)");
            for item in items.iter_mut() {
                *item = item.replace("@HOLE", &wrapped);
            }
            bound.text.clone()
        }
        Scope::Closure => bound.text.replace("@HOLE", &exit_wrap(exit, &hole)),
    };

    // The context.
    let mut extras: Vec<&str> = Vec::new();
    let sib_write = local.sib.as_ref().map_or("@EX += 100;", |s| s.1.as_str());
    if matches!(cx, "closure_sib" | "move_sib") {
        if let Some((r, _)) = &local.sib {
            extras.push(r.as_str());
        }
    }
    let ctx_code = match cx {
        "straight" => stmt,
        "closure_once" => format!("let mut c = || {{\n{stmt}\n}};\nc();"),
        "closure_twice" => format!("let mut c = || {{\n{stmt}\n}};\nc();\nc();"),
        "move_twice" => {
            extras.extend(["m1", "m2"]);
            format!(
                "let mut c = move || -> String {{\n{stmt}\nformat!(\"{{:?}}\", {})\n}};\nlet m1 = c();\nlet m2 = c();",
                root_list(&move_inner, "@EX")
            )
        }
        "for_each" => format!("(0..2).for_each(|_| {{\n{stmt}\n}});"),
        "map" => {
            extras.push("mm");
            format!("let mm: Vec<i64> = (0..2).map(|k| {{\n{stmt}\nk\n}}).collect();")
        }
        "retain" => {
            extras.push("keep");
            format!("let mut keep = vec![1, 2, 3];\nkeep.retain(|k| {{\n{stmt}\n*k != 2\n}});")
        }
        "sort_by" => {
            extras.push("srt");
            format!("let mut srt = vec![2, 1];\nsrt.sort_by(|x, y| {{\n{stmt}\nx.cmp(y)\n}});")
        }
        "two_deep" => {
            format!("let mut c1 = || {{\nlet mut c2 = || {{\n{stmt}\n}};\nc2();\n}};\nc1();")
        }
        "nested_loop" => format!("for _a in 0..2 {{\nfor _b in 0..2 {{\n{stmt}\n}}\n}}"),
        "while_loop" => format!("let mut it = 0;\nwhile it < 2 {{\nit += 1;\n{stmt}\n}}"),
        "helper2" => {
            let params: Vec<String> = tg
                .roots
                .iter()
                .map(|r| format!("{}: &mut {}", r.name, r.ty))
                .collect();
            let params = params.join(", ");
            let pass: Vec<&str> = tg.roots.iter().map(|r| r.name).collect();
            let pass = pass.join(", ");
            let args: Vec<String> = tg
                .roots
                .iter()
                .map(|r| format!("&mut {}", r.name))
                .collect();
            items.push(format!(
                "fn hc_{id}({params}, ex: &mut i64) {{ hd_{id}({pass}, ex); }}"
            ));
            items.push(format!(
                "fn hd_{id}({params}, ex: &mut i64) {{\n{}\n}}",
                stmt.replace("@EX", "(*ex)")
            ));
            format!("hc_{id}({}, &mut ex);", args.join(", "))
        }
        "closure_sib" => {
            format!("let mut c = || {{\n{stmt}\n}};\n{sib_write}\nc();\n{sib_write}\nc();")
        }
        "move_sib" => {
            extras.extend(["m1", "m2"]);
            format!(
                "let mut c = move || -> String {{\n{stmt}\nformat!(\"{{:?}}\", {})\n}};\n{sib_write}\nlet m1 = c();\n{sib_write}\nlet m2 = c();",
                root_list(&move_inner, "@EX")
            )
        }
        _ => unreachable!("context {cx}"),
    };

    // Copies.
    let mut copy_before = String::new();
    let mut copy_after = String::new();
    if matches!(intf, "copy_before" | "copy_after") {
        extras.push("cp");
        let cp_place = local.place.replacen(main_root, "cp", 1);
        let cp_op = if in_kind == out {
            op
        } else {
            OPS.iter()
                .find(|o| o.kind == in_kind)
                .expect("an op of each kind")
        };
        let text = format!(
            "let mut cp = {main_root}.clone();\n{}",
            op_text(
                cp_op,
                &Access::direct(&cp_place),
                "",
                local.sib.as_ref().map_or("0", |s| s.0.as_str())
            )
        );
        if intf == "copy_before" {
            copy_before = text;
        } else {
            copy_after = text;
        }
    }

    // What is printed after.
    let shown: Vec<&str> = tg
        .roots
        .iter()
        .filter(|r| !matches!(cx, "move_twice" | "move_sib") || r.copy || scope == Scope::Outside)
        .map(|r| r.name)
        .collect();
    let mut outs: Vec<&str> = shown;
    outs.push("ex");
    outs.extend(extras);
    let mut body = String::from("let mut ex: i64 = 0;\n");
    for d in &local.decls {
        body.push_str(d);
        body.push('\n');
    }
    for part in [&copy_before, &before_ctx, &ctx_code, &copy_after] {
        if !part.is_empty() {
            body.push_str(part);
            body.push('\n');
        }
    }
    body.push_str(&format!("format!(\"{{:?}}\", ({},))", outs.join(", ")));
    let body = body.replace("@EX", "ex");
    let mut source = String::new();
    if in_kind == Kind::Bag || c.1 {
        source.push_str(BAG_MARK);
    }
    for item in &items {
        source.push_str(&item.replace("@EX", "(*ex)"));
        source.push('\n');
    }
    source.push_str(&format!("pub fn case_{id}() -> String {{\n{body}\n}}\n"));
    Case { id, desc, source }
}

// ---------------------------------------------------------------------------------------------
// Pairwise selection.

type Pair = (usize, usize, usize, usize);

fn pairs_of(c: &MutCombo) -> Vec<Pair> {
    let mut v = Vec::with_capacity(15);
    for a in 0..6 {
        for b in a + 1..6 {
            v.push((a, c.0[a], b, c.0[b]));
        }
    }
    v
}

/// A random valid combination with the given dimensions fixed, filled in a constraint-friendly
/// order; `None` when the attempt dead-ends.
fn complete(fixed: &[Option<usize>; 6], rng: &mut Rng) -> Option<MutCombo> {
    let mut cur = *fixed;
    // binder, op, target, ctx, intf, exit
    for d in [1, 2, 0, 3, 5, 4] {
        if cur[d].is_some() {
            continue;
        }
        let choices: Vec<usize> = (0..MUT_SIZES[d])
            .filter(|&v| {
                let mut t = cur;
                t[d] = Some(v);
                partial_ok(t[0], t[1], t[2], t[3], t[4], t[5])
            })
            .collect();
        if choices.is_empty() {
            return None;
        }
        cur[d] = Some(choices[rng.below(choices.len())]);
    }
    let c = MutCombo(cur.map(|v| v.expect("filled")), false);
    c.valid().then_some(c)
}

/// Every pair of dimension values some valid combination has.
pub fn feasible_pairs() -> BTreeSet<Pair> {
    let mut rng = Rng::new(7);
    let mut out = BTreeSet::new();
    for a in 0..6 {
        for b in a + 1..6 {
            for va in 0..MUT_SIZES[a] {
                for vb in 0..MUT_SIZES[b] {
                    let mut fixed = [None; 6];
                    fixed[a] = Some(va);
                    fixed[b] = Some(vb);
                    if !partial_ok(fixed[0], fixed[1], fixed[2], fixed[3], fixed[4], fixed[5]) {
                        continue;
                    }
                    if (0..200).any(|_| complete(&fixed, &mut rng).is_some()) {
                        out.insert((a, va, b, vb));
                    }
                }
            }
        }
    }
    out
}

/// Greedy pairwise cover of `want` (AETG): for each uncovered pair, the best of `tries`
/// random completions containing it. Skips combinations in `avoid`.
pub fn pairwise(
    want: &BTreeSet<Pair>,
    covered: &BTreeSet<Pair>,
    avoid: &BTreeSet<MutCombo>,
    seed: u64,
    tries: usize,
) -> Vec<MutCombo> {
    let mut rng = Rng::new(seed);
    let mut covered = covered.clone();
    let mut out = Vec::new();
    let mut taken: BTreeSet<MutCombo> = avoid.clone();
    for &(a, va, b, vb) in want {
        if covered.contains(&(a, va, b, vb)) {
            continue;
        }
        let mut fixed = [None; 6];
        fixed[a] = Some(va);
        fixed[b] = Some(vb);
        let mut best: Option<(usize, MutCombo)> = None;
        for _ in 0..tries {
            let Some(c) = complete(&fixed, &mut rng) else {
                continue;
            };
            if taken.contains(&c) {
                continue;
            }
            let gain = pairs_of(&c)
                .iter()
                .filter(|p| want.contains(p) && !covered.contains(p))
                .count();
            if best.as_ref().is_none_or(|(g, _)| gain > *g) {
                best = Some((gain, c));
            }
        }
        if let Some((_, c)) = best {
            covered.extend(pairs_of(&c));
            taken.insert(c);
            out.push(c);
        }
    }
    out
}

/// The pairs `cases` cover.
pub fn covered_pairs(cases: &[MutCombo]) -> BTreeSet<Pair> {
    cases.iter().flat_map(pairs_of).collect()
}

/// Full crossing of dimensions `dims`, the rest random but valid (one completion each).
fn cross(dims: &[usize], seed: u64) -> Vec<MutCombo> {
    let mut rng = Rng::new(seed);
    let mut out = Vec::new();
    let mut idx = vec![0usize; dims.len()];
    loop {
        let mut fixed = [None; 6];
        for (k, &d) in dims.iter().enumerate() {
            fixed[d] = Some(idx[k]);
        }
        if partial_ok(fixed[0], fixed[1], fixed[2], fixed[3], fixed[4], fixed[5]) {
            if let Some(c) = (0..50).find_map(|_| complete(&fixed, &mut rng)) {
                out.push(c);
            }
        }
        // next index
        let mut k = dims.len();
        loop {
            if k == 0 {
                return out;
            }
            k -= 1;
            idx[k] += 1;
            if idx[k] < MUT_SIZES[dims[k]] {
                break;
            }
            idx[k] = 0;
        }
    }
}

/// The dimension values the first version of the corpus crossed in full, by position: the
/// engine passes all of those crossings, so only a sample of them is kept.
const OLD_BINDERS: usize = 26;

/// Whether an op's builtin methods share a name with a method of [`BAG_PRELUDE`]'s type.
fn collides(op: &Op) -> bool {
    op.kind != Kind::Bag
        && [
            ".insert(",
            ".get_or_insert(",
            ".take(",
            ".replace(",
            ".push(",
            ".pop(",
            ".clear(",
            ".sort(",
            ".len(",
            ".swap(",
            ".remove(",
            ".retain(",
            ".map(",
            ".as_mut(",
            ".unwrap(",
        ]
        .iter()
        .any(|m| op.text.contains(m))
}

/// The first selection of `&mut` combinations: a pairwise cover and sampled crossings.
pub fn initial_mut() -> Vec<MutCombo> {
    let want = feasible_pairs();
    let first = pairwise(&want, &BTreeSet::new(), &BTreeSet::new(), 11, 40);
    let mut rng = Rng::new(31);
    // Keeps one in `n`.
    let mut keep = |n: usize| rng.below(n) == 0;
    let mut out = first;
    // binder x context x exit
    out.extend(
        cross(&[1, 3, 4], 21)
            .into_iter()
            .filter(|c| keep(if c.0[1] < OLD_BINDERS { 10 } else { 2 })),
    );
    // binder x interference x exit
    out.extend(
        cross(&[1, 5, 4], 22)
            .into_iter()
            .filter(|c| keep(if c.0[1] < OLD_BINDERS { 10 } else { 2 })),
    );
    // target x binder x op
    out.extend(cross(&[0, 1, 2], 23).into_iter().filter(|c| {
        let old = c.0[1] < OLD_BINDERS && OPS[c.0[2]].kind <= Kind::Strct;
        keep(if old { 14 } else { 3 })
    }));
    // Colliding builtin names, with and without the guest type that declares them.
    let bag: Vec<MutCombo> = cross(&[0, 1, 2], 24)
        .into_iter()
        .filter(|c| collides(&OPS[c.0[2]]) || BINDERS[c.0[1]] == "get_or_insert")
        .filter(|_| keep(4))
        .map(|c| MutCombo(c.0, true))
        .collect();
    out.extend(bag);
    let mut seen = BTreeSet::new();
    out.retain(|c| seen.insert(*c));
    out
}

// ---------------------------------------------------------------------------------------------
// The by-value half.

pub const VAL_TYPES: &[(&str, &str, &str, bool)] = &[
    // name, type, init, Copy
    ("int", "i64", "5", true),
    ("float", "f64", "1.5", true),
    ("string", "String", "String::from(\"ab\")", false),
    ("vec", "Vec<i64>", "vec![3, 1, 2]", false),
    ("tuple", "(i64, String)", "(1, String::from(\"t\"))", false),
    ("strct", "S", "mk_s(1)", false),
    ("opt", "Option<i64>", "Some(4)", true),
    ("enm", "E", "E::B(2)", false),
];

/// Ops on a by-value binding `@q`, per type name.
pub fn val_ops(ty: &str) -> &'static [(&'static str, &'static str)] {
    match ty {
        "int" => &[("add", "@q += 5;"), ("rw", "@q = @q * 3 - 1;")],
        "float" => &[("mul", "@q *= 2.5;"), ("neg", "@q = -@q + 0.25;")],
        "string" => &[
            ("push", "@q.push_str(\"x\");"),
            ("concat", "@q = @q + \"!\";"),
        ],
        "vec" => &[
            ("push", "@q.push(4);"),
            ("index_sort", "@q[0] = 9;\n@q.sort();"),
        ],
        "tuple" => &[("field", "@q.0 += 1;"), ("inner", "@q.1.push('z');")],
        "strct" => &[
            ("fields", "@q.n += 1;\n@q.xs.push(7);"),
            ("method", "@q.inc();"),
            ("method_ret", "@q.n += @q.clone().grow(3);\n@q.grow(2);"),
            ("by_self", "@q = @q.bumped();"),
        ],
        "opt" => &[
            ("none", "@q = None;"),
            ("take", "@q.take();"),
            ("fill", "@q.replace(3);\n*@q.get_or_insert(1) += 1;"),
            ("inner", "if let Some(k) = &mut @q { *k += 1; }"),
            ("map", "@q = @q.map(|v| v * 3);"),
        ],
        "enm" => &[
            ("assign", "@q = E::A;"),
            ("inner", "if let E::B(k) = &mut @q { *k += 10; }"),
        ],
        _ => unreachable!("type {ty}"),
    }
}

pub const VAL_FORMS: &[&str] = &[
    "fn_param",
    "fn_mut_param",
    "fn_tuple_destr",
    "fn_two_deep",
    "closure_typed",
    "closure_rebind",
    "closure_untyped",
    "closure_untyped_helper",
    "closure_destr",
    "closure_chain",
    "closure_chain_untyped",
    "chain_closure_fn",
    "chain_fn_fn",
    "chain_fn_closure_param",
    "chain_loop",
    "map",
    "map_via_closure",
    "move_capture",
    "nonmove_read",
    "nonmove_write",
    "let_destr",
    "for_by_value",
    "if_let_by_value",
    "match_by_value",
    "returned",
    "fn_struct_pat",
    "fn_struct_pat_rename",
    "closure_struct_pat",
    "closure_tuple_pat_typed",
    "fn_nested_pat",
    "let_struct_pat",
    "for_struct_pat",
    "for_tuple_pat",
    "match_struct_pat",
    "map_tuple_pat",
    "method_self",
    "method_mut_self",
    "method_ref_self",
    "method_on_copy",
    "assoc_fn",
    "method_arg",
    "method_chain",
];

pub const VAL_AFTER: &[&str] = &["none", "modify"];

#[derive(Clone, Copy, PartialEq, Eq, Debug, PartialOrd, Ord)]
pub struct ValCombo {
    pub ty: usize,
    pub op: usize,
    pub form: usize,
    pub after: usize,
}

impl ValCombo {
    pub fn desc(&self) -> String {
        let (tn, _, _, _) = VAL_TYPES[self.ty];
        format!(
            "val type={tn} op={} form={} after={}",
            val_ops(tn)[self.op].0,
            VAL_FORMS[self.form],
            VAL_AFTER[self.after]
        )
    }
}

/// Every by-value combination (forms whose result is not a `T` skip `after=modify`).
pub fn all_val() -> Vec<ValCombo> {
    let mut out = Vec::new();
    for (ty, (tn, ..)) in VAL_TYPES.iter().enumerate() {
        for op in 0..val_ops(tn).len() {
            for (form, &f) in VAL_FORMS.iter().enumerate() {
                for after in 0..VAL_AFTER.len() {
                    let returns_t = !matches!(
                        f,
                        "closure_chain"
                            | "closure_chain_untyped"
                            | "chain_closure_fn"
                            | "chain_fn_fn"
                            | "chain_fn_closure_param"
                            | "chain_loop"
                            | "map"
                            | "map_via_closure"
                            | "nonmove_write"
                            | "for_by_value"
                    );
                    if after == 1 && !returns_t {
                        continue;
                    }
                    out.push(ValCombo {
                        ty,
                        op,
                        form,
                        after,
                    });
                }
            }
        }
    }
    out
}

pub fn build_val(c: &ValCombo) -> Case {
    let desc = c.desc();
    let id = case_id(&desc);
    let (tn, ty, init, copy) = VAL_TYPES[c.ty];
    let m_on = |q: &str| val_ops(tn)[c.op].1.replace("@q", q);
    let m = m_on("q");
    // `x` passed by value.
    let pass = |v: &str| {
        if copy {
            v.to_string()
        } else {
            format!("{v}.clone()")
        }
    };
    let px = pass("x");
    let pq = pass("q");
    let mut items = Vec::new();
    let mut setup = String::new();
    let mut extras: Vec<&str> = Vec::new();
    let expr = match VAL_FORMS[c.form] {
        "fn_param" => {
            items.push(format!("fn hv_{id}(q: {ty}) -> {ty} {{\nlet mut q = q;\n{m}\nq\n}}"));
            format!("hv_{id}({px})")
        }
        "fn_mut_param" => {
            items.push(format!("fn hv_{id}(mut q: {ty}) -> {ty} {{\n{m}\nq\n}}"));
            format!("hv_{id}({px})")
        }
        "fn_tuple_destr" => {
            items.push(format!(
                "fn hv_{id}((mut q, k): ({ty}, i64)) -> {ty} {{\n{m}\nlet _ = k;\nq\n}}"
            ));
            format!("hv_{id}(({px}, 1))")
        }
        "fn_two_deep" => {
            items.push(format!("fn hv_{id}(q: {ty}) -> {ty} {{ hw_{id}(q) }}"));
            items.push(format!("fn hw_{id}(mut q: {ty}) -> {ty} {{\n{m}\nq\n}}"));
            format!("hv_{id}({px})")
        }
        "closure_typed" => {
            setup = format!("let hv = |mut q: {ty}| -> {ty} {{\n{m}\nq\n}};");
            format!("hv({px})")
        }
        "closure_rebind" => {
            setup = format!("let hv = |q: {ty}| -> {ty} {{\nlet mut q = q;\n{m}\nq\n}};");
            format!("hv({px})")
        }
        "closure_untyped" => {
            setup = format!("let hv = |mut q| {{\n{m}\nq\n}};");
            format!("hv({px})")
        }
        "closure_untyped_helper" => {
            items.push(format!(
                "fn pass_{id}(q: {ty}, f: impl Fn({ty}) -> {ty}) -> {ty} {{ f(q) }}"
            ));
            format!("pass_{id}({px}, |mut q| {{\n{m}\nq\n}})")
        }
        "closure_destr" => {
            setup =
                format!("let hv = |(mut q, k): ({ty}, i64)| -> {ty} {{\n{m}\nlet _ = k;\nq\n}};");
            format!("hv(({px}, 1))")
        }
        "closure_chain" => {
            setup = format!(
                "let inc = |mut q: {ty}| -> {ty} {{\n{m}\nq\n}};\nlet hv = |q: {ty}| {{\nlet a = inc({pq});\nlet b = inc({pq});\n(a, b, q)\n}};"
            );
            format!("hv({px})")
        }
        "closure_chain_untyped" => {
            setup = format!(
                "let inc = |mut q| {{\n{m}\nq\n}};\nlet hv = |q: {ty}| {{\nlet a = inc({pq});\n(a, q)\n}};"
            );
            format!("hv({px})")
        }
        "chain_closure_fn" => {
            items.push(format!("fn inc_{id}(mut q: {ty}) -> {ty} {{\n{m}\nq\n}}"));
            setup = format!(
                "let hv = |q: {ty}| {{\nlet a = inc_{id}({pq});\nlet b = inc_{id}({pq});\n(a, b, q)\n}};"
            );
            format!("hv({px})")
        }
        "chain_fn_fn" => {
            items.push(format!("fn inc_{id}(mut q: {ty}) -> {ty} {{\n{m}\nq\n}}"));
            items.push(format!(
                "fn hv_{id}(q: {ty}) -> ({ty}, {ty}, {ty}) {{\nlet a = inc_{id}({pq});\nlet b = inc_{id}({pq});\n(a, b, q)\n}}"
            ));
            format!("hv_{id}({px})")
        }
        "chain_fn_closure_param" => {
            items.push(format!(
                "fn hv_{id}(q: {ty}, inc: impl Fn({ty}) -> {ty}) -> ({ty}, {ty}, {ty}) {{\nlet a = inc({pq});\nlet b = inc({pq});\n(a, b, q)\n}}"
            ));
            format!("hv_{id}({px}, |mut q: {ty}| -> {ty} {{\n{m}\nq\n}})")
        }
        "chain_loop" => {
            setup = format!("let inc = |mut q: {ty}| -> {ty} {{\n{m}\nq\n}};");
            format!(
                "{{\nlet mut out = Vec::new();\nfor q in vec![{px}] {{\nout.push(inc({pq}));\nout.push(q);\n}}\nout\n}}"
            )
        }
        "map" => format!(
            "vec![{px}, {px}].into_iter().map(|mut q| {{\n{m}\nq\n}}).collect::<Vec<{ty}>>()"
        ),
        "map_via_closure" => {
            setup = format!("let inc = |mut q: {ty}| -> {ty} {{\n{m}\nq\n}};");
            format!(
                "vec![{px}].into_iter().map(|q| {{\nlet a = inc({pq});\n(a, q)\n}}).collect::<Vec<({ty}, {ty})>>()"
            )
        }
        "move_capture" => {
            let mx = m_on("xc");
            setup = format!(
                "let mut xc = {px};\nlet mut c = move || -> {ty} {{\n{mx}\n{}\n}};",
                pass("xc")
            );
            if copy {
                extras.push("xc");
            }
            "c()".into()
        }
        "nonmove_read" => {
            setup = format!("let c = || -> {ty} {{\nlet mut q = {px};\n{m}\nq\n}};");
            "c()".into()
        }
        "nonmove_write" => {
            setup = format!("let mut c = || {{\n{}\n}};", m_on("x"));
            "c()".into()
        }
        "let_destr" => format!("{{\nlet (mut q, _k) = ({px}, 0);\n{m}\nq\n}}"),
        "for_by_value" => format!(
            "{{\nlet mut out = Vec::new();\nfor mut q in vec![{px}] {{\n{m}\nout.push(q);\n}}\nout\n}}"
        ),
        "if_let_by_value" => {
            format!("if let Some(mut q) = Some({px}) {{\n{m}\nq\n}} else {{\n{px}\n}}")
        }
        "match_by_value" => format!("match {px} {{\nmut q => {{\n{m}\nq\n}}\n}}"),
        "returned" => {
            items.push(format!("fn hv_{id}(q: {ty}) -> {ty} {{ q }}"));
            format!("{{\nlet mut q = hv_{id}({px});\n{m}\nq\n}}")
        }
        // Forms over a struct of the case's own holding the value.
        f => {
            items.push(format!(
                "#[derive(Debug, Clone, PartialEq)]\nstruct P_{id} {{ q: {ty}, k: i64 }}"
            ));
            let mk = format!("P_{id} {{ q: {px}, k: 1 }}");
            let mut method = |sig: &str, body: &str| {
                items.push(format!("impl P_{id} {{\nfn go{sig} {{\n{body}\n}}\n}}"));
            };
            let mself = m_on("self.q");
            match f {
                "fn_struct_pat" => {
                    items.push(format!(
                        "fn hv_{id}(P_{id} {{ mut q, k }}: P_{id}) -> {ty} {{\n{m}\nlet _ = k;\nq\n}}"
                    ));
                    format!("hv_{id}({mk})")
                }
                "fn_struct_pat_rename" => {
                    items.push(format!(
                        "fn hv_{id}(P_{id} {{ q: mut x, .. }}: P_{id}) -> {ty} {{\n{}\nx\n}}",
                        m_on("x")
                    ));
                    format!("hv_{id}({mk})")
                }
                "closure_struct_pat" => {
                    setup = format!(
                        "let hv = |P_{id} {{ mut q, .. }}: P_{id}| -> {ty} {{\n{m}\nq\n}};"
                    );
                    format!("hv({mk})")
                }
                "closure_tuple_pat_typed" => {
                    setup = format!(
                        "let hv = |k: i64, (_, mut q): (i64, {ty})| -> {ty} {{\n{m}\nlet _ = k;\nq\n}};"
                    );
                    format!("hv(2, (1, {px}))")
                }
                "fn_nested_pat" => {
                    items.push(format!(
                        "fn hv_{id}((P_{id} {{ mut q, .. }}, (_, k)): (P_{id}, (i64, i64))) -> {ty} {{\n{m}\nlet _ = k;\nq\n}}"
                    ));
                    format!("hv_{id}(({mk}, (1, 2)))")
                }
                "let_struct_pat" => {
                    setup = format!("let p = {mk};");
                    format!("{{\nlet P_{id} {{ mut q, .. }} = p.clone();\n{m}\nq\n}}")
                }
                "for_struct_pat" => {
                    setup = format!("let p = vec![{mk}];");
                    format!(
                        "{{\nlet mut out = {px};\nfor P_{id} {{ mut q, .. }} in p.clone() {{\n{m}\nout = q;\n}}\nout\n}}"
                    )
                }
                "for_tuple_pat" => {
                    setup = format!("let p = vec![({px}, 1)];");
                    format!(
                        "{{\nlet mut out = {px};\nfor (mut q, _) in p.clone() {{\n{m}\nout = q;\n}}\nout\n}}"
                    )
                }
                "match_struct_pat" => {
                    setup = format!("let p = {mk};");
                    format!("match p.clone() {{\nP_{id} {{ mut q, .. }} => {{\n{m}\nq\n}}\n}}")
                }
                "map_tuple_pat" => {
                    setup = format!("let p = vec![({px}, 1)];");
                    format!(
                        "p.clone().into_iter().map(|(mut q, _)| {{\n{m}\nq\n}}).collect::<Vec<{ty}>>()[0].clone()"
                    )
                }
                "method_self" => {
                    method(&format!("(self) -> {ty}"), &format!("let mut q = self.q;\n{m}\nq"));
                    setup = format!("let p = {mk};");
                    extras.push("p");
                    "p.clone().go()".into()
                }
                "method_mut_self" => {
                    method(&format!("(mut self) -> {ty}"), &format!("{mself}\nself.q"));
                    setup = format!("let p = {mk};");
                    extras.push("p");
                    "p.clone().go()".into()
                }
                "method_ref_self" => {
                    method(
                        &format!("(&self) -> {ty}"),
                        &format!("let mut q = self.q.clone();\n{m}\nq"),
                    );
                    setup = format!("let p = {mk};");
                    extras.push("p");
                    "p.go()".into()
                }
                "method_on_copy" => {
                    method(&format!("(&mut self) -> {ty}"), &format!("{mself}\nself.q.clone()"));
                    setup = format!("let p = {mk};");
                    extras.push("p");
                    "{\nlet mut c = p.clone();\nc.go();\nc.go()\n}".into()
                }
                "assoc_fn" => {
                    method(&format!("(mut q: {ty}) -> {ty}"), &format!("{m}\nq"));
                    format!("P_{id}::go({px})")
                }
                "method_arg" => {
                    method(&format!("(&self, mut q: {ty}) -> {ty}"), &format!("{m}\nq"));
                    setup = format!("let p = {mk};");
                    extras.push("p");
                    format!("p.go({px})")
                }
                "method_chain" => {
                    method(&format!("(mut self) -> P_{id}"), &format!("{mself}\nself"));
                    setup = format!("let p = {mk};");
                    extras.push("p");
                    "p.clone().go().go().q".into()
                }
                f => unreachable!("form {f}"),
            }
        }
    };
    let mut body = format!("let mut x: {ty} = {init};\n");
    if !setup.is_empty() {
        body.push_str(&setup);
        body.push('\n');
    }
    body.push_str(&format!("let mut y = {expr};\nlet y2 = {expr};\n"));
    if VAL_AFTER[c.after] == "modify" {
        body.push_str(&m_on("y"));
        body.push('\n');
    }
    let mut outs = vec!["x", "y", "y2"];
    outs.extend(extras);
    body.push_str(&format!("format!(\"{{:?}}\", ({},))", outs.join(", ")));
    let mut source = String::new();
    for item in &items {
        source.push_str(item);
        source.push('\n');
    }
    source.push_str(&format!("pub fn case_{id}() -> String {{\n{body}\n}}\n"));
    Case { id, desc, source }
}

/// The name of value `v` of `&mut` dimension `d`.
pub fn dim_value(d: usize, v: usize) -> String {
    match d {
        0 => TARGETS[v].into(),
        1 => BINDERS[v].into(),
        2 => format!("{:?}.{}", OPS[v].kind, OPS[v].name),
        3 => CONTEXTS[v].into(),
        4 => EXITS[v].into(),
        _ => INTERFERENCES[v].into(),
    }
}

/// Parses a `mut ..` descriptor back to its combination.
pub fn parse_mut_desc(desc: &str) -> Option<MutCombo> {
    let mut v = [0usize; 6];
    let rest = desc.strip_prefix("mut ")?;
    let (rest, bag) = match rest.strip_suffix(" bag") {
        Some(r) => (r, true),
        None => (rest, false),
    };
    for (d, part) in rest.split(' ').enumerate() {
        let (_, val) = part.split_once('=')?;
        v[d] = match d {
            0 => TARGETS.iter().position(|x| *x == val)?,
            1 => BINDERS.iter().position(|x| *x == val)?,
            2 => OPS
                .iter()
                .position(|o| format!("{:?}.{}", o.kind, o.name) == val)?,
            3 => CONTEXTS.iter().position(|x| *x == val)?,
            4 => EXITS.iter().position(|x| *x == val)?,
            5 => INTERFERENCES.iter().position(|x| *x == val)?,
            _ => return None,
        };
    }
    Some(MutCombo(v, bag))
}
