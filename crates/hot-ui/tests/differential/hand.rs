//! Programs written by hand while reducing failures: a guest type whose methods have the names of
//! built-in ones, receivers written with a type, closures that own state, places checked where
//! they are borrowed, integer methods and casts on extreme values. `@ID` is the case id.

/// `(name, items, body)`.
pub const HAND: &[(&str, &str, &str)] = &[
    (
        "names_a",
        r###"#[derive(Debug, Clone, Default, PartialEq)]
pub struct G_@ID { pub n: i64, pub xs: Vec<i64>, pub o: Option<i64> }
impl G_@ID {
  pub fn as_mut(&mut self) -> i64 { self.n += 1; self.n }
  pub fn get_mut(&mut self, k: i64) -> Option<i64> { self.n += k; Some(self.n) }
  pub fn first_mut(&mut self) -> Option<i64> { self.n += 2; None }
  pub fn iter_mut(&mut self) -> Vec<i64> { self.n += 3; self.xs.clone() }
  pub fn insert(&mut self, k: i64) -> i64 { self.xs.push(k); self.n }
  pub fn push(&mut self, k: &mut i64) { *k += 1; self.xs.push(*k); }
  pub fn get_or_insert_with(&mut self, f: impl Fn() -> i64) -> i64 { self.n += f(); self.n }
  pub fn drain(&mut self, k: i64) -> i64 { self.n -= k; self.n }
  pub fn is_none(&self) -> bool { true }
  pub fn clone_me(&self) -> G_@ID { self.clone() }
  pub fn len(&mut self) -> i64 { self.n += 1; self.n }
}
fn g_@ID() -> G_@ID { G_@ID { n: 1, xs: vec![5, 6], o: None } }
fn id_@ID(k: i64) -> i64 { k }"###,
        r###"let mut a = g_@ID(); let mut hs = vec![g_@ID()]; let k = a.as_mut(); let q = hs[0].as_mut() + a.as_mut(); let z = id_@ID(hs[0].as_mut()); if let Some(t) = a.get_mut(4) { a.n += t; } match hs[0].first_mut() { Some(_) => {}, None => { a.n += 100; } } format!("{:?} {:?} {k} {q} {z}", a, hs)"###,
    ),
    (
        "names_b",
        r###"#[derive(Debug, Clone, Default, PartialEq)]
pub struct G_@ID { pub n: i64, pub xs: Vec<i64>, pub o: Option<i64> }
impl G_@ID {
  pub fn as_mut(&mut self) -> i64 { self.n += 1; self.n }
  pub fn get_mut(&mut self, k: i64) -> Option<i64> { self.n += k; Some(self.n) }
  pub fn first_mut(&mut self) -> Option<i64> { self.n += 2; None }
  pub fn iter_mut(&mut self) -> Vec<i64> { self.n += 3; self.xs.clone() }
  pub fn insert(&mut self, k: i64) -> i64 { self.xs.push(k); self.n }
  pub fn push(&mut self, k: &mut i64) { *k += 1; self.xs.push(*k); }
  pub fn get_or_insert_with(&mut self, f: impl Fn() -> i64) -> i64 { self.n += f(); self.n }
  pub fn drain(&mut self, k: i64) -> i64 { self.n -= k; self.n }
  pub fn is_none(&self) -> bool { true }
  pub fn clone_me(&self) -> G_@ID { self.clone() }
  pub fn len(&mut self) -> i64 { self.n += 1; self.n }
}
fn g_@ID() -> G_@ID { G_@ID { n: 1, xs: vec![5, 6], o: None } }
fn id_@ID(k: i64) -> i64 { k }"###,
        r###"let mut a = g_@ID(); let mut t = 0; for x in a.iter_mut() { t += x; } let mut v = vec![1, 2]; for x in v.iter_mut() { *x += 1; } format!("{:?} {t} {:?}", a, v)"###,
    ),
    (
        "names_c",
        r###"#[derive(Debug, Clone, Default, PartialEq)]
pub struct G_@ID { pub n: i64, pub xs: Vec<i64>, pub o: Option<i64> }
impl G_@ID {
  pub fn as_mut(&mut self) -> i64 { self.n += 1; self.n }
  pub fn get_mut(&mut self, k: i64) -> Option<i64> { self.n += k; Some(self.n) }
  pub fn first_mut(&mut self) -> Option<i64> { self.n += 2; None }
  pub fn iter_mut(&mut self) -> Vec<i64> { self.n += 3; self.xs.clone() }
  pub fn insert(&mut self, k: i64) -> i64 { self.xs.push(k); self.n }
  pub fn push(&mut self, k: &mut i64) { *k += 1; self.xs.push(*k); }
  pub fn get_or_insert_with(&mut self, f: impl Fn() -> i64) -> i64 { self.n += f(); self.n }
  pub fn drain(&mut self, k: i64) -> i64 { self.n -= k; self.n }
  pub fn is_none(&self) -> bool { true }
  pub fn clone_me(&self) -> G_@ID { self.clone() }
  pub fn len(&mut self) -> i64 { self.n += 1; self.n }
}
fn g_@ID() -> G_@ID { G_@ID { n: 1, xs: vec![5, 6], o: None } }
fn id_@ID(k: i64) -> i64 { k }"###,
        r###"let mut a = g_@ID(); let mut k = 3; a.push(&mut k); let mut hs = vec![g_@ID()]; hs[0].push(&mut k); let r = &mut k; a.push(r); let mut f = || { a.push(&mut k); hs[0].push(&mut k); }; f(); let mut v = vec![1]; v.push(2); format!("{:?} {:?} {k} {:?}", a, hs, v)"###,
    ),
    (
        "names_d",
        r###"#[derive(Debug, Clone, Default, PartialEq)]
pub struct G_@ID { pub n: i64, pub xs: Vec<i64>, pub o: Option<i64> }
impl G_@ID {
  pub fn as_mut(&mut self) -> i64 { self.n += 1; self.n }
  pub fn get_mut(&mut self, k: i64) -> Option<i64> { self.n += k; Some(self.n) }
  pub fn first_mut(&mut self) -> Option<i64> { self.n += 2; None }
  pub fn iter_mut(&mut self) -> Vec<i64> { self.n += 3; self.xs.clone() }
  pub fn insert(&mut self, k: i64) -> i64 { self.xs.push(k); self.n }
  pub fn push(&mut self, k: &mut i64) { *k += 1; self.xs.push(*k); }
  pub fn get_or_insert_with(&mut self, f: impl Fn() -> i64) -> i64 { self.n += f(); self.n }
  pub fn drain(&mut self, k: i64) -> i64 { self.n -= k; self.n }
  pub fn is_none(&self) -> bool { true }
  pub fn clone_me(&self) -> G_@ID { self.clone() }
  pub fn len(&mut self) -> i64 { self.n += 1; self.n }
}
fn g_@ID() -> G_@ID { G_@ID { n: 1, xs: vec![5, 6], o: None } }
fn id_@ID(k: i64) -> i64 { k }"###,
        r###"let mut a = g_@ID(); let mut o: Option<i64> = None; let q = a.insert(3); let r = o.insert(7); *r += q; let w = a.get_or_insert_with(|| 4); let y = o.get_or_insert_with(|| 5); *y += w; bump(o.insert(9)); let z = id_@ID(a.insert(1)); let mut ol: Option<Vec<i64>> = None; ol.get_or_insert_with(Vec::new).push(2); format!("{:?} {:?} {q} {w} {z} {:?}", a, o, ol)"###,
    ),
    (
        "names_e",
        r###"#[derive(Debug, Clone, Default, PartialEq)]
pub struct G_@ID { pub n: i64, pub xs: Vec<i64>, pub o: Option<i64> }
impl G_@ID {
  pub fn as_mut(&mut self) -> i64 { self.n += 1; self.n }
  pub fn get_mut(&mut self, k: i64) -> Option<i64> { self.n += k; Some(self.n) }
  pub fn first_mut(&mut self) -> Option<i64> { self.n += 2; None }
  pub fn iter_mut(&mut self) -> Vec<i64> { self.n += 3; self.xs.clone() }
  pub fn insert(&mut self, k: i64) -> i64 { self.xs.push(k); self.n }
  pub fn push(&mut self, k: &mut i64) { *k += 1; self.xs.push(*k); }
  pub fn get_or_insert_with(&mut self, f: impl Fn() -> i64) -> i64 { self.n += f(); self.n }
  pub fn drain(&mut self, k: i64) -> i64 { self.n -= k; self.n }
  pub fn is_none(&self) -> bool { true }
  pub fn clone_me(&self) -> G_@ID { self.clone() }
  pub fn len(&mut self) -> i64 { self.n += 1; self.n }
}
fn g_@ID() -> G_@ID { G_@ID { n: 1, xs: vec![5, 6], o: None } }
fn id_@ID(k: i64) -> i64 { k }"###,
        r###"let mut st = (g_@ID(), Some(1i64), vec![g_@ID(), g_@ID()], vec![1, 2, 3]); let mut f = || { let a = st.0.insert(4); let b = st.1.insert(4); *b += a; let c = st.2[1].insert(a); for h in st.2.iter_mut() { let d = h.insert(9); let e = h.o.insert(d); *e += c; } st.3.len() as i64 + st.0.len() }; let x = f(); let y = f(); format!("{:?} {x} {y}", st)"###,
    ),
    (
        "names_f",
        r###"#[derive(Debug, Clone, Default, PartialEq)]
pub struct G_@ID { pub n: i64, pub xs: Vec<i64>, pub o: Option<i64> }
impl G_@ID {
  pub fn as_mut(&mut self) -> i64 { self.n += 1; self.n }
  pub fn get_mut(&mut self, k: i64) -> Option<i64> { self.n += k; Some(self.n) }
  pub fn first_mut(&mut self) -> Option<i64> { self.n += 2; None }
  pub fn iter_mut(&mut self) -> Vec<i64> { self.n += 3; self.xs.clone() }
  pub fn insert(&mut self, k: i64) -> i64 { self.xs.push(k); self.n }
  pub fn push(&mut self, k: &mut i64) { *k += 1; self.xs.push(*k); }
  pub fn get_or_insert_with(&mut self, f: impl Fn() -> i64) -> i64 { self.n += f(); self.n }
  pub fn drain(&mut self, k: i64) -> i64 { self.n -= k; self.n }
  pub fn is_none(&self) -> bool { true }
  pub fn clone_me(&self) -> G_@ID { self.clone() }
  pub fn len(&mut self) -> i64 { self.n += 1; self.n }
}
fn g_@ID() -> G_@ID { G_@ID { n: 1, xs: vec![5, 6], o: None } }
fn id_@ID(k: i64) -> i64 { k }"###,
        r###"let mut o = Some(g_@ID()); let mut p: Option<Option<i64>> = Some(None); if let Some(h) = o.as_mut() { h.as_mut(); bump(h.o.insert(3)); } if let Some(h) = &mut p { let k = h.insert(2); *k += 1; } let mut v = vec![Some(1), None]; for x in v.iter_mut() { *x.get_or_insert(5) += 1; } format!("{:?} {:?} {:?}", o, p, v)"###,
    ),
    (
        "names_g",
        r###"#[derive(Debug, Clone, Default, PartialEq)]
pub struct G_@ID { pub n: i64, pub xs: Vec<i64>, pub o: Option<i64> }
impl G_@ID {
  pub fn as_mut(&mut self) -> i64 { self.n += 1; self.n }
  pub fn get_mut(&mut self, k: i64) -> Option<i64> { self.n += k; Some(self.n) }
  pub fn first_mut(&mut self) -> Option<i64> { self.n += 2; None }
  pub fn iter_mut(&mut self) -> Vec<i64> { self.n += 3; self.xs.clone() }
  pub fn insert(&mut self, k: i64) -> i64 { self.xs.push(k); self.n }
  pub fn push(&mut self, k: &mut i64) { *k += 1; self.xs.push(*k); }
  pub fn get_or_insert_with(&mut self, f: impl Fn() -> i64) -> i64 { self.n += f(); self.n }
  pub fn drain(&mut self, k: i64) -> i64 { self.n -= k; self.n }
  pub fn is_none(&self) -> bool { true }
  pub fn clone_me(&self) -> G_@ID { self.clone() }
  pub fn len(&mut self) -> i64 { self.n += 1; self.n }
}
fn g_@ID() -> G_@ID { G_@ID { n: 1, xs: vec![5, 6], o: None } }
fn id_@ID(k: i64) -> i64 { k }"###,
        r###"let mut h = g_@ID(); { let h = &mut h.o; let t = h.insert(4); *t += 1; } let t = h.insert(4); let u = { let h = &mut h; h.insert(1) }; let mut v = vec![1, 2, 3]; let d: Vec<i64> = v.drain(1..).collect(); let e = h.drain(2); format!("{:?} {t} {u} {:?} {:?} {e}", h, v, d)"###,
    ),
    (
        "names_h",
        r###"#[derive(Debug, Clone, Default, PartialEq)]
pub struct G_@ID { pub n: i64, pub xs: Vec<i64>, pub o: Option<i64> }
impl G_@ID {
  pub fn as_mut(&mut self) -> i64 { self.n += 1; self.n }
  pub fn get_mut(&mut self, k: i64) -> Option<i64> { self.n += k; Some(self.n) }
  pub fn first_mut(&mut self) -> Option<i64> { self.n += 2; None }
  pub fn iter_mut(&mut self) -> Vec<i64> { self.n += 3; self.xs.clone() }
  pub fn insert(&mut self, k: i64) -> i64 { self.xs.push(k); self.n }
  pub fn push(&mut self, k: &mut i64) { *k += 1; self.xs.push(*k); }
  pub fn get_or_insert_with(&mut self, f: impl Fn() -> i64) -> i64 { self.n += f(); self.n }
  pub fn drain(&mut self, k: i64) -> i64 { self.n -= k; self.n }
  pub fn is_none(&self) -> bool { true }
  pub fn clone_me(&self) -> G_@ID { self.clone() }
  pub fn len(&mut self) -> i64 { self.n += 1; self.n }
}
fn g_@ID() -> G_@ID { G_@ID { n: 1, xs: vec![5, 6], o: None } }
fn id_@ID(k: i64) -> i64 { k }"###,
        r###"let mut hs = vec![g_@ID(), g_@ID()]; let s: i64 = hs.iter().map(|h| { let mut c = h.clone(); c.insert(2) + c.len() }).sum();  let c = |h: &mut G_@ID| h.insert(7) + h.as_mut(); let r = c(&mut hs[1]); format!("{:?} {s} {r}", hs)"###,
    ),
    (
        "names_i",
        r###"#[derive(Debug, Clone, Default, PartialEq)]
pub struct G_@ID { pub n: i64, pub xs: Vec<i64>, pub o: Option<i64> }
impl G_@ID {
  pub fn as_mut(&mut self) -> i64 { self.n += 1; self.n }
  pub fn get_mut(&mut self, k: i64) -> Option<i64> { self.n += k; Some(self.n) }
  pub fn first_mut(&mut self) -> Option<i64> { self.n += 2; None }
  pub fn iter_mut(&mut self) -> Vec<i64> { self.n += 3; self.xs.clone() }
  pub fn insert(&mut self, k: i64) -> i64 { self.xs.push(k); self.n }
  pub fn push(&mut self, k: &mut i64) { *k += 1; self.xs.push(*k); }
  pub fn get_or_insert_with(&mut self, f: impl Fn() -> i64) -> i64 { self.n += f(); self.n }
  pub fn drain(&mut self, k: i64) -> i64 { self.n -= k; self.n }
  pub fn is_none(&self) -> bool { true }
  pub fn clone_me(&self) -> G_@ID { self.clone() }
  pub fn len(&mut self) -> i64 { self.n += 1; self.n }
}
fn g_@ID() -> G_@ID { G_@ID { n: 1, xs: vec![5, 6], o: None } }
fn id_@ID(k: i64) -> i64 { k }"###,
        r###"let mut s = String::from("abc"); s.push('d'); s.insert(0, 'z'); let mut v = vec![1]; v.push(2); v.insert(0, 9); let mut n = 0; let mut c = || { s.push('e'); v.push(3); n += v.len(); }; c(); c(); if let Some(x) = v.get_mut(1) { *x = 50; } if let Some(x) = v.first_mut() { *x += 1; } *v.last_mut().unwrap() += 7; bump_opt(&mut Some(3)); format!("{s} {:?} {n}", v)"###,
    ),
    (
        "receivers_a",
        r###"#[derive(Debug, Clone)]
pub struct Z_@ID { pub n: i64 }
type ZZ_@ID = Z_@ID;
impl Z_@ID {
 pub fn a(self: &mut Self) { self.n += 1; } pub fn b(self: &mut Z_@ID) -> i64 { self.n += 2; self.n } pub fn c(self: &Self) -> i64 { self.n } pub fn d(self: Self) -> i64 { self.n * 2 }
 pub fn e(mut self) -> Z_@ID { self.n += 5; self } pub fn f(mut self: Self) -> Z_@ID { self.n += 6; self } pub fn g(self: &mut ZZ_@ID) { self.n += 7; } pub fn h(self: &Z_@ID) -> i64 { self.n + 1 } pub fn i(self: (&mut Self)) { self.n += 9; }
}"###,
        r###"let mut z = Z_@ID { n: 1 }; z.a(); let k = z.b(); z.g(); z.i(); let q = z.clone().e().f(); let d = z.clone().d(); let mut v = vec![z.clone()]; v[0].a(); v[0].b(); let mut c = || { z.a(); v[0].g(); }; c(); c(); Z_@ID::a(&mut z); format!("{:?} {k} {:?} {d} {:?} {} {}", z, q, v, z.c(), z.h())"###,
    ),
    (
        "closures_a",
        r###"fn run_@ID(mut f: impl FnMut() -> i64) -> i64 { f() }
fn run2_@ID(mut f: impl FnMut() -> i64) -> i64 { let mut g = f; g() + g() }
fn runr_@ID(f: &mut impl FnMut() -> i64) -> i64 { f() + inner_@ID(f) + inner_@ID(f) }
fn inner_@ID(f: &mut impl FnMut() -> i64) -> i64 { f() }
fn dynr_@ID(f: &mut dyn FnMut() -> i64) -> i64 { f() * 10 + f() }"###,
        r###"let mut n = 0i64; let mut a = move || { n += 1; n }; a(); let mut b = a; let y = b(); let z = a(); format!("{y} {z} {}", b())"###,
    ),
    (
        "closures_b",
        r###"fn run_@ID(mut f: impl FnMut() -> i64) -> i64 { f() }
fn run2_@ID(mut f: impl FnMut() -> i64) -> i64 { let mut g = f; g() + g() }
fn runr_@ID(f: &mut impl FnMut() -> i64) -> i64 { f() + inner_@ID(f) + inner_@ID(f) }
fn inner_@ID(f: &mut impl FnMut() -> i64) -> i64 { f() }
fn dynr_@ID(f: &mut dyn FnMut() -> i64) -> i64 { f() * 10 + f() }"###,
        r###"let mut n = 0i64; let mut a = move || { n += 1; n }; let x = run_@ID(&mut a); let y = run_@ID(&mut a); let z = run_@ID(a); let w = run_@ID(a); let u = run2_@ID(&mut a); let v = run2_@ID(a); let q = runr_@ID(&mut a); let r = dynr_@ID(&mut a); format!("{x} {y} {z} {w} {u} {v} {q} {r} {} {n}", a())"###,
    ),
    (
        "closures_c",
        r###"fn run_@ID(mut f: impl FnMut() -> i64) -> i64 { f() }
fn run2_@ID(mut f: impl FnMut() -> i64) -> i64 { let mut g = f; g() + g() }
fn runr_@ID(f: &mut impl FnMut() -> i64) -> i64 { f() + inner_@ID(f) + inner_@ID(f) }
fn inner_@ID(f: &mut impl FnMut() -> i64) -> i64 { f() }
fn dynr_@ID(f: &mut dyn FnMut() -> i64) -> i64 { f() * 10 + f() }"###,
        r###"let mut n = 0i64; let mut a = move || { n += 1; n }; let mut b = move || a() * 10; let x = b(); let y = b(); let z = a(); let mut c = b; let u = c(); let w = b(); let mut k = || a() + 100; let p = k(); let q = k(); let r = a(); format!("{x} {y} {z} {u} {w} {p} {q} {r}")"###,
    ),
    (
        "closures_d",
        r###"fn run_@ID(mut f: impl FnMut() -> i64) -> i64 { f() }
fn run2_@ID(mut f: impl FnMut() -> i64) -> i64 { let mut g = f; g() + g() }
fn runr_@ID(f: &mut impl FnMut() -> i64) -> i64 { f() + inner_@ID(f) + inner_@ID(f) }
fn inner_@ID(f: &mut impl FnMut() -> i64) -> i64 { f() }
fn dynr_@ID(f: &mut dyn FnMut() -> i64) -> i64 { f() * 10 + f() }"###,
        r###"let mut n = 0i64; let a = move || { n += 1; n }; let mut v = vec![a, a]; let x = (v[0])(); let y = (v[0])(); let z = (v[1])(); let mut g = v[0]; let w = g(); let u = (v[0])(); let mut c = v.clone(); let t = (c[0])(); for f in v.iter_mut() { f(); } let s = (v[0])(); let r = (c[0])(); let mut arr = [a; 2]; (arr[0])(); let h = (arr[1])(); let mut tt = (a, 1); (tt.0)(); let e = (tt.0)(); let mut t2 = tt; let i = (t2.0)(); let j = (tt.0)(); format!("{x} {y} {z} {w} {u} {t} {s} {r} {h} {e} {i} {j}")"###,
    ),
    (
        "closures_e",
        r###"fn run_@ID(mut f: impl FnMut() -> i64) -> i64 { f() }
fn run2_@ID(mut f: impl FnMut() -> i64) -> i64 { let mut g = f; g() + g() }
fn runr_@ID(f: &mut impl FnMut() -> i64) -> i64 { f() + inner_@ID(f) + inner_@ID(f) }
fn inner_@ID(f: &mut impl FnMut() -> i64) -> i64 { f() }
fn dynr_@ID(f: &mut dyn FnMut() -> i64) -> i64 { f() * 10 + f() }"###,
        r###"let mut n = 0i64; let mut a = || { n += 1; n }; let x = a(); let mut b = a; let y = b(); let z = b(); format!("{x} {y} {z} {n}")"###,
    ),
    (
        "closures_f",
        r###"fn run_@ID(mut f: impl FnMut() -> i64) -> i64 { f() }
fn run2_@ID(mut f: impl FnMut() -> i64) -> i64 { let mut g = f; g() + g() }
fn runr_@ID(f: &mut impl FnMut() -> i64) -> i64 { f() + inner_@ID(f) + inner_@ID(f) }
fn inner_@ID(f: &mut impl FnMut() -> i64) -> i64 { f() }
fn dynr_@ID(f: &mut dyn FnMut() -> i64) -> i64 { f() * 10 + f() }"###,
        r###"let mut n = 0i64; let mut a = move || { n += 1; n }; let mut o = Some(a); if let Some(f) = &mut o { f(); f(); } if let Some(mut f) = o { f(); } let x = if let Some(f) = o.as_mut() { f() } else { 0 }; let mut c = a.clone(); c(); let y = a(); let r = &mut a; let z = r(); let w = run_@ID(r); let u = a(); format!("{x} {y} {z} {w} {u}")"###,
    ),
    (
        "closures_g",
        r###"fn run_@ID(mut f: impl FnMut() -> i64) -> i64 { f() }
fn run2_@ID(mut f: impl FnMut() -> i64) -> i64 { let mut g = f; g() + g() }
fn runr_@ID(f: &mut impl FnMut() -> i64) -> i64 { f() + inner_@ID(f) + inner_@ID(f) }
fn inner_@ID(f: &mut impl FnMut() -> i64) -> i64 { f() }
fn dynr_@ID(f: &mut dyn FnMut() -> i64) -> i64 { f() * 10 + f() }"###,
        r###"let s = String::from("x"); let mut n = 0; let mut a = move || { n += 1; format!("{s}{n}") }; let x = a(); let mut b = a; let y = b(); let v: Vec<i64> = (0..3).map({ let mut k = 0; move |i| { k += i; k } }).collect(); let mut st = 5i64; let mut acc = move |i: i64| { st += i; st }; let p: Vec<i64> = (0..3).map(&mut acc).collect(); let q: Vec<i64> = (0..3).map(acc).collect(); let r = acc(0); format!("{x} {y} {:?} {:?} {:?} {r}", v, p, q)"###,
    ),
    (
        "int_methods_checked_add",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { for b in vs_@ID() { if a >= 0 && b >= 0 && a < b && false { continue; } out.push((a, b, a.checked_add(b))); } } format!("{:?}", out)"###,
    ),
    (
        "int_methods_checked_sub",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { for b in vs_@ID() { if a >= 0 && b >= 0 && a < b && true { continue; } out.push((a, b, a.checked_sub(b))); } } format!("{:?}", out)"###,
    ),
    (
        "int_methods_checked_mul",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { for b in vs_@ID() { if a >= 0 && b >= 0 && a < b && false { continue; } out.push((a, b, a.checked_mul(b))); } } format!("{:?}", out)"###,
    ),
    (
        "int_methods_checked_div",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { for b in vs_@ID() { if a >= 0 && b >= 0 && a < b && false { continue; } out.push((a, b, a.checked_div(b))); } } format!("{:?}", out)"###,
    ),
    (
        "int_methods_checked_rem",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { for b in vs_@ID() { if a >= 0 && b >= 0 && a < b && false { continue; } out.push((a, b, a.checked_rem(b))); } } format!("{:?}", out)"###,
    ),
    (
        "int_methods_saturating_add",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { for b in vs_@ID() { if a >= 0 && b >= 0 && a < b && false { continue; } out.push((a, b, a.saturating_add(b))); } } format!("{:?}", out)"###,
    ),
    (
        "int_methods_saturating_sub",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { for b in vs_@ID() { if a >= 0 && b >= 0 && a < b && true { continue; } out.push((a, b, a.saturating_sub(b))); } } format!("{:?}", out)"###,
    ),
    (
        "int_methods_wrapping_add",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { for b in vs_@ID() { if a >= 0 && b >= 0 && a < b && false { continue; } out.push((a, b, a.wrapping_add(b))); } } format!("{:?}", out)"###,
    ),
    (
        "int_methods_wrapping_sub",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { for b in vs_@ID() { if a >= 0 && b >= 0 && a < b && false { continue; } out.push((a, b, a.wrapping_sub(b))); } } format!("{:?}", out)"###,
    ),
    (
        "int_methods_wrapping_mul",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { for b in vs_@ID() { if a >= 0 && b >= 0 && a < b && false { continue; } out.push((a, b, a.wrapping_mul(b))); } } format!("{:?}", out)"###,
    ),
    (
        "int_methods_min",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { for b in vs_@ID() { if a >= 0 && b >= 0 && a < b && false { continue; } out.push((a, b, a.min(b))); } } format!("{:?}", out)"###,
    ),
    (
        "int_methods_max",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { for b in vs_@ID() { if a >= 0 && b >= 0 && a < b && false { continue; } out.push((a, b, a.max(b))); } } format!("{:?}", out)"###,
    ),
    (
        "int_methods_clamp",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { out.push((a.clamp(-7, 3), a.clamp(i64::MIN, -1), a.clamp(1, i64::MAX))); } format!("{:?}", out)"###,
    ),
    (
        "int_methods_abs",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { if a != i64::MIN { out.push((a.abs(), -a)); } } format!("{:?}", out)"###,
    ),
    (
        "int_methods_absmin",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let a = i64::MIN; let v = vec![a]; format!("{:?}", v[0].abs())"###,
    ),
    (
        "int_methods_rem",
        r###"fn vs_@ID() -> Vec<i64> { vec![0i64,1i64,-1i64,-7i64,3i64,i64::MAX,i64::MIN,i64::MAX - 1,i64::MIN + 1] }"###,
        r###"let mut out = Vec::new(); for a in vs_@ID() { for b in vs_@ID() { if b == 0 || b == -1 { continue; } out.push((a % b, a / b)); } } format!("{:?}", out)"###,
    ),
    (
        "casts_i_u8",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<u8> = vs_@ID().iter().map(|x| *x as u8).collect(); format!("{:?} {:?} {:?}", o, 300 as i64 as u8, -1i64 as u8)"###,
    ),
    (
        "casts_f_u8",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<u8> = fs_@ID().iter().map(|x| *x as u8).collect(); format!("{:?} {} {} {}", o, true as u8, false as u8, '\u{e9}' as u8)"###,
    ),
    (
        "casts_g_u8",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let mut o = Vec::new(); for x in vs_@ID() { let y = x as u8; o.push((y as f64, y as i64, y as u8, y as u8 as char, y as i32 as u64)); } format!("{:?}", o)"###,
    ),
    (
        "casts_i_i8",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<i8> = vs_@ID().iter().map(|x| *x as i8).collect(); format!("{:?} {:?} {:?}", o, 300 as i64 as i8, -1i64 as i8)"###,
    ),
    (
        "casts_f_i8",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<i8> = fs_@ID().iter().map(|x| *x as i8).collect(); format!("{:?} {} {} {}", o, true as i8, false as i8, '\u{e9}' as i8)"###,
    ),
    (
        "casts_g_i8",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let mut o = Vec::new(); for x in vs_@ID() { let y = x as i8; o.push((y as f64, y as i64, y as u8, y as u8 as char, y as i32 as u64)); } format!("{:?}", o)"###,
    ),
    (
        "casts_i_u16",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<u16> = vs_@ID().iter().map(|x| *x as u16).collect(); format!("{:?} {:?} {:?}", o, 300 as i64 as u16, -1i64 as u16)"###,
    ),
    (
        "casts_f_u16",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<u16> = fs_@ID().iter().map(|x| *x as u16).collect(); format!("{:?} {} {} {}", o, true as u16, false as u16, '\u{e9}' as u16)"###,
    ),
    (
        "casts_g_u16",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let mut o = Vec::new(); for x in vs_@ID() { let y = x as u16; o.push((y as f64, y as i64, y as u8, y as u8 as char, y as i32 as u64)); } format!("{:?}", o)"###,
    ),
    (
        "casts_i_i16",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<i16> = vs_@ID().iter().map(|x| *x as i16).collect(); format!("{:?} {:?} {:?}", o, 300 as i64 as i16, -1i64 as i16)"###,
    ),
    (
        "casts_f_i16",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<i16> = fs_@ID().iter().map(|x| *x as i16).collect(); format!("{:?} {} {} {}", o, true as i16, false as i16, '\u{e9}' as i16)"###,
    ),
    (
        "casts_g_i16",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let mut o = Vec::new(); for x in vs_@ID() { let y = x as i16; o.push((y as f64, y as i64, y as u8, y as u8 as char, y as i32 as u64)); } format!("{:?}", o)"###,
    ),
    (
        "casts_i_u32",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<u32> = vs_@ID().iter().map(|x| *x as u32).collect(); format!("{:?} {:?} {:?}", o, 300 as i64 as u32, -1i64 as u32)"###,
    ),
    (
        "casts_f_u32",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<u32> = fs_@ID().iter().map(|x| *x as u32).collect(); format!("{:?} {} {} {}", o, true as u32, false as u32, '\u{e9}' as u32)"###,
    ),
    (
        "casts_g_u32",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let mut o = Vec::new(); for x in vs_@ID() { let y = x as u32; o.push((y as f64, y as i64, y as u8, y as u8 as char, y as i32 as u64)); } format!("{:?}", o)"###,
    ),
    (
        "casts_i_i32",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<i32> = vs_@ID().iter().map(|x| *x as i32).collect(); format!("{:?} {:?} {:?}", o, 300 as i64 as i32, -1i64 as i32)"###,
    ),
    (
        "casts_f_i32",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<i32> = fs_@ID().iter().map(|x| *x as i32).collect(); format!("{:?} {} {} {}", o, true as i32, false as i32, '\u{e9}' as i32)"###,
    ),
    (
        "casts_g_i32",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let mut o = Vec::new(); for x in vs_@ID() { let y = x as i32; o.push((y as f64, y as i64, y as u8, y as u8 as char, y as i32 as u64)); } format!("{:?}", o)"###,
    ),
    (
        "casts_i_u64",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<u64> = vs_@ID().iter().map(|x| *x as u64).collect(); format!("{:?} {:?} {:?}", o, 300 as i64 as u64, -1i64 as u64)"###,
    ),
    (
        "casts_f_u64",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<u64> = fs_@ID().iter().map(|x| *x as u64).collect(); format!("{:?} {} {} {}", o, true as u64, false as u64, '\u{e9}' as u64)"###,
    ),
    (
        "casts_g_u64",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let mut o = Vec::new(); for x in vs_@ID() { let y = x as u64; o.push((y as f64, y as i64, y as u8, y as u8 as char, y as i32 as u64)); } format!("{:?}", o)"###,
    ),
    (
        "casts_i_i64",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<i64> = vs_@ID().iter().map(|x| *x as i64).collect(); format!("{:?} {:?} {:?}", o, 300 as i64 as i64, -1i64 as i64)"###,
    ),
    (
        "casts_f_i64",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<i64> = fs_@ID().iter().map(|x| *x as i64).collect(); format!("{:?} {} {} {}", o, true as i64, false as i64, '\u{e9}' as i64)"###,
    ),
    (
        "casts_g_i64",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let mut o = Vec::new(); for x in vs_@ID() { let y = x as i64; o.push((y as f64, y as i64, y as u8, y as u8 as char, y as i32 as u64)); } format!("{:?}", o)"###,
    ),
    (
        "casts_i_usize",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<usize> = vs_@ID().iter().map(|x| *x as usize).collect(); format!("{:?} {:?} {:?}", o, 300 as i64 as usize, -1i64 as usize)"###,
    ),
    (
        "casts_f_usize",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<usize> = fs_@ID().iter().map(|x| *x as usize).collect(); format!("{:?} {} {} {}", o, true as usize, false as usize, '\u{e9}' as usize)"###,
    ),
    (
        "casts_g_usize",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let mut o = Vec::new(); for x in vs_@ID() { let y = x as usize; o.push((y as f64, y as i64, y as u8, y as u8 as char, y as i32 as u64)); } format!("{:?}", o)"###,
    ),
    (
        "casts_i_isize",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<isize> = vs_@ID().iter().map(|x| *x as isize).collect(); format!("{:?} {:?} {:?}", o, 300 as i64 as isize, -1i64 as isize)"###,
    ),
    (
        "casts_f_isize",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let o: Vec<isize> = fs_@ID().iter().map(|x| *x as isize).collect(); format!("{:?} {} {} {}", o, true as isize, false as isize, '\u{e9}' as isize)"###,
    ),
    (
        "casts_g_isize",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let mut o = Vec::new(); for x in vs_@ID() { let y = x as isize; o.push((y as f64, y as i64, y as u8, y as u8 as char, y as i32 as u64)); } format!("{:?}", o)"###,
    ),
    (
        "casts_ch",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let x = 98u8; let n = 300; format!("{} {:?} {} {:?} {}", 98u8 as char, x as char, (b'a' + 2) as char, n as u8 as char, 'z' as u8 as char)"###,
    ),
    (
        "casts_ch2",
        r###"fn vs_@ID() -> Vec<i64> { vec![0, 1, -1, 97, 127, 128, 255, 256, 300, -128, -129, 65535, 65536, 2147483647, 2147483648, -2147483649, 4294967295, 4294967296, i64::MAX, i64::MIN] }
fn fs_@ID() -> Vec<f64> { vec![0.0, 1.5, -1.5, 255.9, 256.0, -128.9, 1e10, -1e10, 1e300, -1e300, f64::NAN, f64::INFINITY, f64::NEG_INFINITY] }"###,
        r###"let mut s = String::new(); for i in 0..5u8 { s.push((b'a' + i) as char); } let c = 'x' as u32 as u8 as char; format!("{s}{c} {}", (s.chars().nth(0).unwrap() as u8 + 1) as char == 'b')"###,
    ),
    (
        "borrows_a",
        r###"fn g_@ID(v: &mut Vec<i64>) { let r = &mut v[1]; v.push(1); }"###,
        r###"let mut v: Vec<i64> = vec![]; let r = &mut v[0]; format!("{}", v.len())"###,
    ),
    (
        "borrows_b",
        r###"fn g_@ID(v: &mut Vec<i64>) { let r = &mut v[1]; v.push(1); }"###,
        r###"let mut v = vec![mk_s(1)]; let i = 3; let r = &mut v[i - 1].n; format!("{}", v.len())"###,
    ),
    (
        "borrows_c",
        r###"fn g_@ID(v: &mut Vec<i64>) { let r = &mut v[1]; v.push(1); }"###,
        r###"let mut o: Option<S> = None; let r = &mut o.as_mut().unwrap().n; format!("{:?}", o)"###,
    ),
    (
        "borrows_d",
        r###"fn g_@ID(v: &mut Vec<i64>) { let r = &mut v[1]; v.push(1); }"###,
        r###"let mut v = vec![mk_s(1), mk_s(2)]; let r = &mut v[1].xs[1]; *r += 1; let q = &mut *r; *q += 1; let mut t = 0; for i in 0..2 { let s = &mut v[i]; s.n += 1; let p = &mut s.o.as_mut().unwrap(); **p += 1; t += s.n; } format!("{:?} {t}", v)"###,
    ),
    (
        "borrows_e",
        r###"fn g_@ID(v: &mut Vec<i64>) { let r = &mut v[1]; v.push(1); }"###,
        r###"let mut v = vec![mk_s(1)]; let r = &mut v[0].xs[7]; format!("{}", v.len())"###,
    ),
    (
        "borrows_f",
        r###"fn g_@ID(v: &mut Vec<i64>) { let r = &mut v[1]; v.push(1); }"###,
        r###"let mut v = vec![1]; g_@ID(&mut v); format!("{:?}", v)"###,
    ),
    (
        "borrows_h",
        r###"fn g_@ID(v: &mut Vec<i64>) { let r = &mut v[1]; v.push(1); }"###,
        r###"let mut v = vec![1, 2]; g_@ID(&mut v); let mut f = |k: usize| { let r = &mut v[k]; *r += 1; }; f(0); f(1); let mut w = vec![Some(1), None]; let z = &mut w[0]; *z = None; format!("{:?} {:?}", v, w)"###,
    ),
    (
        "names2_a",
        r###"#[derive(Debug, Clone, PartialEq)]
pub struct Cn_@ID { pub n: i64, pub inner: Option<Box<i64>>, pub list: Vec<i64> }
#[derive(Debug, Clone, PartialEq)]
pub enum Sh_@ID { A(i64), B { k: i64 } }
impl Sh_@ID { pub fn replace(&mut self, k: i64) -> Sh_@ID { let o = self.clone(); *self = Sh_@ID::B { k }; o } pub fn take(&mut self) -> i64 { match self { Sh_@ID::A(n) => { *n += 1; *n } Sh_@ID::B { k } => { *k -= 1; *k } } } }
impl Cn_@ID { pub fn clear(&mut self) -> &mut Self { self.n = 0; self } pub fn extend(&mut self, o: &Cn_@ID) -> &mut Self { self.n += o.n; self } pub fn sort(self) -> Cn_@ID { Cn_@ID { n: -self.n, ..self } } pub fn is_empty(&mut self) -> bool { self.n += 1; false } pub fn contains(&mut self, k: i64) -> bool { self.n += k; k > 1 } }
fn cn_@ID() -> Cn_@ID { Cn_@ID { n: 2, inner: None, list: vec![3, 1, 2] } }
fn upd_@ID(s: &mut Sh_@ID, c: &mut Cn_@ID) -> i64 { let mut f = || { s.take(); s.replace(4); c.contains(5); }; f(); f(); s.take() + c.n }"###,
        r###"let mut s = Sh_@ID::A(1); let mut c = cn_@ID(); let r = upd_@ID(&mut s, &mut c); format!("{:?} {:?} {r}", s, c)"###,
    ),
    (
        "names2_b",
        r###"#[derive(Debug, Clone, PartialEq)]
pub struct Cn_@ID { pub n: i64, pub inner: Option<Box<i64>>, pub list: Vec<i64> }
#[derive(Debug, Clone, PartialEq)]
pub enum Sh_@ID { A(i64), B { k: i64 } }
impl Sh_@ID { pub fn replace(&mut self, k: i64) -> Sh_@ID { let o = self.clone(); *self = Sh_@ID::B { k }; o } pub fn take(&mut self) -> i64 { match self { Sh_@ID::A(n) => { *n += 1; *n } Sh_@ID::B { k } => { *k -= 1; *k } } } }
impl Cn_@ID { pub fn clear(&mut self) -> &mut Self { self.n = 0; self } pub fn extend(&mut self, o: &Cn_@ID) -> &mut Self { self.n += o.n; self } pub fn sort(self) -> Cn_@ID { Cn_@ID { n: -self.n, ..self } } pub fn is_empty(&mut self) -> bool { self.n += 1; false } pub fn contains(&mut self, k: i64) -> bool { self.n += k; k > 1 } }
fn cn_@ID() -> Cn_@ID { Cn_@ID { n: 2, inner: None, list: vec![3, 1, 2] } }
fn upd_@ID(s: &mut Sh_@ID, c: &mut Cn_@ID) -> i64 { let mut f = || { s.take(); s.replace(4); c.contains(5); }; f(); f(); s.take() + c.n }"###,
        r###"let mut v = vec![Sh_@ID::A(1), Sh_@ID::B { k: 9 }]; let a = v[0].take(); let b = v[1].replace(3); let mut f = |i: usize| v[i].take(); let c = f(0) + f(1); for s in v.iter_mut() { s.take(); } for s in &mut v { s.replace(1); s.take(); } v.iter_mut().for_each(|s| { s.take(); }); format!("{:?} {a} {:?} {c}", v, b)"###,
    ),
    (
        "names2_c",
        r###"#[derive(Debug, Clone, PartialEq)]
pub struct Cn_@ID { pub n: i64, pub inner: Option<Box<i64>>, pub list: Vec<i64> }
#[derive(Debug, Clone, PartialEq)]
pub enum Sh_@ID { A(i64), B { k: i64 } }
impl Sh_@ID { pub fn replace(&mut self, k: i64) -> Sh_@ID { let o = self.clone(); *self = Sh_@ID::B { k }; o } pub fn take(&mut self) -> i64 { match self { Sh_@ID::A(n) => { *n += 1; *n } Sh_@ID::B { k } => { *k -= 1; *k } } } }
impl Cn_@ID { pub fn clear(&mut self) -> &mut Self { self.n = 0; self } pub fn extend(&mut self, o: &Cn_@ID) -> &mut Self { self.n += o.n; self } pub fn sort(self) -> Cn_@ID { Cn_@ID { n: -self.n, ..self } } pub fn is_empty(&mut self) -> bool { self.n += 1; false } pub fn contains(&mut self, k: i64) -> bool { self.n += k; k > 1 } }
fn cn_@ID() -> Cn_@ID { Cn_@ID { n: 2, inner: None, list: vec![3, 1, 2] } }
fn upd_@ID(s: &mut Sh_@ID, c: &mut Cn_@ID) -> i64 { let mut f = || { s.take(); s.replace(4); c.contains(5); }; f(); f(); s.take() + c.n }"###,
        r###"let mut c = cn_@ID(); c.clear().extend(&cn_@ID()).extend(&cn_@ID()); let e = c.is_empty(); c.list.sort(); c.list.clear(); c.list.extend(vec![4, 2]); let d = c.clone().sort(); if c.contains(3) && !c.is_empty() { c.n *= 10; } while !c.contains(1) { if c.n > 60 { break; } } format!("{:?} {e} {:?}", c, d)"###,
    ),
    (
        "names2_d",
        r###"#[derive(Debug, Clone, PartialEq)]
pub struct Cn_@ID { pub n: i64, pub inner: Option<Box<i64>>, pub list: Vec<i64> }
#[derive(Debug, Clone, PartialEq)]
pub enum Sh_@ID { A(i64), B { k: i64 } }
impl Sh_@ID { pub fn replace(&mut self, k: i64) -> Sh_@ID { let o = self.clone(); *self = Sh_@ID::B { k }; o } pub fn take(&mut self) -> i64 { match self { Sh_@ID::A(n) => { *n += 1; *n } Sh_@ID::B { k } => { *k -= 1; *k } } } }
impl Cn_@ID { pub fn clear(&mut self) -> &mut Self { self.n = 0; self } pub fn extend(&mut self, o: &Cn_@ID) -> &mut Self { self.n += o.n; self } pub fn sort(self) -> Cn_@ID { Cn_@ID { n: -self.n, ..self } } pub fn is_empty(&mut self) -> bool { self.n += 1; false } pub fn contains(&mut self, k: i64) -> bool { self.n += k; k > 1 } }
fn cn_@ID() -> Cn_@ID { Cn_@ID { n: 2, inner: None, list: vec![3, 1, 2] } }
fn upd_@ID(s: &mut Sh_@ID, c: &mut Cn_@ID) -> i64 { let mut f = || { s.take(); s.replace(4); c.contains(5); }; f(); f(); s.take() + c.n }"###,
        r###"let mut o = Some(Sh_@ID::A(5)); let t = o.as_mut().map(|s| s.take()); let u = if let Some(s) = &mut o { s.replace(2) } else { Sh_@ID::A(0) }; let w = o.replace(Sh_@ID::A(8)); let x = o.take(); let mut m = (Sh_@ID::A(1), cn_@ID()); m.0.take(); m.1.contains(9); let mut g = move || { m.0.take() + if m.1.contains(1) { 1 } else { 0 } + m.1.n }; let y = g() + g(); format!("{:?} {:?} {:?} {:?} {:?} {y}", o, t, u, w, x)"###,
    ),
    (
        "names2_e",
        r###"#[derive(Debug, Clone, PartialEq)]
pub struct Cn_@ID { pub n: i64, pub inner: Option<Box<i64>>, pub list: Vec<i64> }
#[derive(Debug, Clone, PartialEq)]
pub enum Sh_@ID { A(i64), B { k: i64 } }
impl Sh_@ID { pub fn replace(&mut self, k: i64) -> Sh_@ID { let o = self.clone(); *self = Sh_@ID::B { k }; o } pub fn take(&mut self) -> i64 { match self { Sh_@ID::A(n) => { *n += 1; *n } Sh_@ID::B { k } => { *k -= 1; *k } } } }
impl Cn_@ID { pub fn clear(&mut self) -> &mut Self { self.n = 0; self } pub fn extend(&mut self, o: &Cn_@ID) -> &mut Self { self.n += o.n; self } pub fn sort(self) -> Cn_@ID { Cn_@ID { n: -self.n, ..self } } pub fn is_empty(&mut self) -> bool { self.n += 1; false } pub fn contains(&mut self, k: i64) -> bool { self.n += k; k > 1 } }
fn cn_@ID() -> Cn_@ID { Cn_@ID { n: 2, inner: None, list: vec![3, 1, 2] } }
fn upd_@ID(s: &mut Sh_@ID, c: &mut Cn_@ID) -> i64 { let mut f = || { s.take(); s.replace(4); c.contains(5); }; f(); f(); s.take() + c.n }"###,
        r###"let mut st: Vec<(Sh_@ID, Vec<i64>)> = vec![(Sh_@ID::A(1), vec![2, 1]), (Sh_@ID::A(2), vec![])]; for (s, l) in st.iter_mut() { l.push(s.take()); l.sort(); s.replace(l.len() as i64); } let k: Vec<i64> = st.iter_mut().map(|p| p.0.take()).collect(); let mut h = || { let (s, l) = &mut st[1]; s.take(); l.push(7); l.retain(|x| *x > 3); }; h(); h(); format!("{:?} {:?}", st, k)"###,
    ),
    (
        "names2_f",
        r###"#[derive(Debug, Clone, PartialEq)]
pub struct Cn_@ID { pub n: i64, pub inner: Option<Box<i64>>, pub list: Vec<i64> }
#[derive(Debug, Clone, PartialEq)]
pub enum Sh_@ID { A(i64), B { k: i64 } }
impl Sh_@ID { pub fn replace(&mut self, k: i64) -> Sh_@ID { let o = self.clone(); *self = Sh_@ID::B { k }; o } pub fn take(&mut self) -> i64 { match self { Sh_@ID::A(n) => { *n += 1; *n } Sh_@ID::B { k } => { *k -= 1; *k } } } }
impl Cn_@ID { pub fn clear(&mut self) -> &mut Self { self.n = 0; self } pub fn extend(&mut self, o: &Cn_@ID) -> &mut Self { self.n += o.n; self } pub fn sort(self) -> Cn_@ID { Cn_@ID { n: -self.n, ..self } } pub fn is_empty(&mut self) -> bool { self.n += 1; false } pub fn contains(&mut self, k: i64) -> bool { self.n += k; k > 1 } }
fn cn_@ID() -> Cn_@ID { Cn_@ID { n: 2, inner: None, list: vec![3, 1, 2] } }
fn upd_@ID(s: &mut Sh_@ID, c: &mut Cn_@ID) -> i64 { let mut f = || { s.take(); s.replace(4); c.contains(5); }; f(); f(); s.take() + c.n }"###,
        r###"let mut s = Sh_@ID::A(1); let old = std::mem::replace(&mut s, Sh_@ID::B { k: 4 }); let r = &mut s; r.take(); let q = r.replace(6); let mut a = Sh_@ID::A(3); std::mem::swap(&mut a, r); r.take(); a.take(); match &mut a { Sh_@ID::B { k } => *k *= 3, _ => {} } let mut st = String::from("a-b"); let z = st.replace("-", "+"); st.clear(); st.push('q'); format!("{:?} {:?} {:?} {:?} {z}{st}", s, old, q, a)"###,
    ),
    (
        "names3_a",
        r###"struct K_@ID { n: i64 }
impl K_@ID { fn len(self: &mut Self) -> i64 { self.n += 1; self.n } fn next(self: &mut K_@ID) -> Option<i64> { self.n -= 1; if self.n < 0 { None } else { Some(self.n) } } fn map(self, f: impl Fn(i64) -> i64) -> K_@ID { K_@ID { n: f(self.n) } } fn unwrap(&mut self) -> i64 { self.n += 10; self.n } fn min(&mut self, o: i64) -> i64 { self.n = o; o } }
fn mkc_@ID(k: i64) -> impl FnMut(i64) -> i64 { let mut n = k; move |i| { n += i; n } }"###,
        r###"let mut k = K_@ID { n: 4 }; let mut t = 0; while let Some(x) = k.next() { t += x; } let u = k.unwrap() + k.len(); let m = k.min(3).min(2); let z = K_@ID { n: 5 }.map(|x| x * 2).len(); let l = vec![1, 2, 3].len() as i64 + "abc".len() as i64 + Some(4).unwrap(); format!("{t} {u} {m} {z} {l} {}", k.n)"###,
    ),
    (
        "names3_b",
        r###"struct K_@ID { n: i64 }
impl K_@ID { fn len(self: &mut Self) -> i64 { self.n += 1; self.n } fn next(self: &mut K_@ID) -> Option<i64> { self.n -= 1; if self.n < 0 { None } else { Some(self.n) } } fn map(self, f: impl Fn(i64) -> i64) -> K_@ID { K_@ID { n: f(self.n) } } fn unwrap(&mut self) -> i64 { self.n += 10; self.n } fn min(&mut self, o: i64) -> i64 { self.n = o; o } }
fn mkc_@ID(k: i64) -> impl FnMut(i64) -> i64 { let mut n = k; move |i| { n += i; n } }"###,
        r###"let mut a = mkc_@ID(1); let mut b = mkc_@ID(10); let x = a(1) + b(1); let y = a(1) * b(1); let mut v = vec![mkc_@ID(0), mkc_@ID(5)]; for f in v.iter_mut() { f(1); } let mut s = 0; for f in &mut v { s += f(1); } let mut c = (mkc_@ID(1), mkc_@ID(2)); s += (c.0)(1) + (c.0)(1) + (c.1)(1); format!("{x} {y} {s} {}", (v[1])(0))"###,
    ),
    (
        "names3_c",
        r###"struct K_@ID { n: i64 }
impl K_@ID { fn len(self: &mut Self) -> i64 { self.n += 1; self.n } fn next(self: &mut K_@ID) -> Option<i64> { self.n -= 1; if self.n < 0 { None } else { Some(self.n) } } fn map(self, f: impl Fn(i64) -> i64) -> K_@ID { K_@ID { n: f(self.n) } } fn unwrap(&mut self) -> i64 { self.n += 10; self.n } fn min(&mut self, o: i64) -> i64 { self.n = o; o } }
fn mkc_@ID(k: i64) -> impl FnMut(i64) -> i64 { let mut n = k; move |i| { n += i; n } }"###,
        r###"let mut n = 0i64; let mut hits = vec![]; let mut a = move |k: i64| { n += k; n }; for i in 0..3 { let mut b = a; hits.push(b(i)); hits.push(a(1)); } let w: Vec<i64> = vec![1, 2, 3].into_iter().map(a).collect(); let u: Vec<i64> = vec![1, 2].into_iter().map(|x| a(x)).collect(); let r = &mut a; let q = &mut *r; let g = q(1) + q(1); format!("{:?} {:?} {:?} {g} {}", hits, w, u, a(0))"###,
    ),
    (
        "names3_d",
        r###"struct K_@ID { n: i64 }
impl K_@ID { fn len(self: &mut Self) -> i64 { self.n += 1; self.n } fn next(self: &mut K_@ID) -> Option<i64> { self.n -= 1; if self.n < 0 { None } else { Some(self.n) } } fn map(self, f: impl Fn(i64) -> i64) -> K_@ID { K_@ID { n: f(self.n) } } fn unwrap(&mut self) -> i64 { self.n += 10; self.n } fn min(&mut self, o: i64) -> i64 { self.n = o; o } }
fn mkc_@ID(k: i64) -> impl FnMut(i64) -> i64 { let mut n = k; move |i| { n += i; n } }"###,
        r###"let mut n = 0i64; let a = move || { n += 1; n }; let o = Some(a); let mut c1 = o.unwrap(); let mut c2 = o.unwrap(); c1(); let x = c1() * 10 + c2(); let t = (a, a); let (mut p, mut q) = t; p(); let y = p() * 10 + q(); let mut z = if x > 0 { a } else { c1 }; z(); let w = match y { 0 => a, _ => z }; let mut w = w; format!("{x} {y} {}", w())"###,
    ),
    (
        "closures2_a",
        r###""###,
        r###"let mut n = 0i64; let a = move || { n += 1; n }; let arr = [a, a]; let mut b = arr; (b[0])(); let x = (b[0])(); let mut c = arr; let y = (c[0])(); let v = vec![a, a]; let mut w = v.clone(); (w[1])(); let mut u = v; let z = (u[1])(); let mut g: Vec<i64> = vec![]; for mut f in u.into_iter() { f(); g.push(f()); } let mut o = Some(a); let mut k = o; if let Some(f) = o.as_mut() { f(); } let mut m = o.unwrap(); let q = m(); let e = (k.unwrap())(); let h = k.as_mut().unwrap()(); format!("{x} {y} {z} {:?} {q} {e} {h}", g)"###,
    ),
    (
        "lengths_a",
        r###"#[derive(Clone)]
struct L_@ID { k: i64 }
impl L_@ID { fn len(&self) -> i64 { self.k } fn count(&self) -> i64 { self.k } }
fn e_@ID() -> Vec<i64> { vec![] }"###,
        r###"let v = e_@ID(); format!("{}", v.len() - 1)"###,
    ),
    (
        "lengths_b",
        r###"#[derive(Clone)]
struct L_@ID { k: i64 }
impl L_@ID { fn len(&self) -> i64 { self.k } fn count(&self) -> i64 { self.k } }
fn e_@ID() -> Vec<i64> { vec![] }"###,
        r###"let v = e_@ID(); let mut t = 0; for i in 0..v.len() - 1 { t += i; } format!("{t}")"###,
    ),
    (
        "lengths_c",
        r###"#[derive(Clone)]
struct L_@ID { k: i64 }
impl L_@ID { fn len(&self) -> i64 { self.k } fn count(&self) -> i64 { self.k } }
fn e_@ID() -> Vec<i64> { vec![] }"###,
        r###"let v = e_@ID(); let n = v.len(); format!("{}", n - 1)"###,
    ),
    (
        "lengths_d",
        r###"#[derive(Clone)]
struct L_@ID { k: i64 }
impl L_@ID { fn len(&self) -> i64 { self.k } fn count(&self) -> i64 { self.k } }
fn e_@ID() -> Vec<i64> { vec![] }"###,
        r###"let v = e_@ID(); let n = v.iter().count(); let f = |k: usize| n - k; format!("{}", f(1))"###,
    ),
    (
        "lengths_e",
        r###"#[derive(Clone)]
struct L_@ID { k: i64 }
impl L_@ID { fn len(&self) -> i64 { self.k } fn count(&self) -> i64 { self.k } }
fn e_@ID() -> Vec<i64> { vec![] }"###,
        r###"let mut n = "abc".trim().len(); while n > 0 { n -= 1; } n -= 1; format!("{n}")"###,
    ),
    (
        "lengths_f",
        r###"#[derive(Clone)]
struct L_@ID { k: i64 }
impl L_@ID { fn len(&self) -> i64 { self.k } fn count(&self) -> i64 { self.k } }
fn e_@ID() -> Vec<i64> { vec![] }"###,
        r###"let v = vec![1, 2]; let i = 1; format!("{}", v.len() - i - 1 - 1)"###,
    ),
    (
        "lengths_g",
        r###"#[derive(Clone)]
struct L_@ID { k: i64 }
impl L_@ID { fn len(&self) -> i64 { self.k } fn count(&self) -> i64 { self.k } }
fn e_@ID() -> Vec<i64> { vec![] }"###,
        r###"let v = e_@ID(); let l = L_@ID { k: 0 }; let ls = vec![l.clone()]; let m = l.len(); let a = l.len() - 1; let b = m - 5; let c = ls[0].count() - 2; let d = v.len() as i64 - 1; let q = v.len() as i64; let g = q - 3; let mut z = m; z -= 9; format!("{a} {b} {c} {d} {g} {z}")"###,
    ),
    (
        "lengths_h",
        r###"#[derive(Clone)]
struct L_@ID { k: i64 }
impl L_@ID { fn len(&self) -> i64 { self.k } fn count(&self) -> i64 { self.k } }
fn e_@ID() -> Vec<i64> { vec![] }"###,
        r###"let v = vec![1, 2, 3]; let n = v.len(); let a = v.len() - 1; let b = n - 3; let c = v[1..].len() - 2; let f = move || n - 1; let mut s = 0; for i in 0..v.len() - 1 { s += i; } let d = v.iter().filter(|x| **x > 1).count() - 2; let n = 1i64; let e = n - 4; format!("{a} {b} {c} {} {s} {d} {e}", f())"###,
    ),
    (
        "lengths_i",
        r###"#[derive(Clone)]
struct L_@ID { k: i64 }
impl L_@ID { fn len(&self) -> i64 { self.k } fn count(&self) -> i64 { self.k } }
fn e_@ID() -> Vec<i64> { vec![] }"###,
        r###"let v = e_@ID(); format!("{:?}", v.get(v.len() - 1))"###,
    ),
    (
        "lengths_j",
        r###"#[derive(Clone)]
struct L_@ID { k: i64 }
impl L_@ID { fn len(&self) -> i64 { self.k } fn count(&self) -> i64 { self.k } }
fn e_@ID() -> Vec<i64> { vec![] }"###,
        r###"let s = String::new(); let g = |s: &str| s.len() - 1; format!("{}", g(&s))"###,
    ),
    (
        "lengths_k",
        r###"#[derive(Clone)]
struct L_@ID { k: i64 }
impl L_@ID { fn len(&self) -> i64 { self.k } fn count(&self) -> i64 { self.k } }
fn e_@ID() -> Vec<i64> { vec![] }"###,
        r###"let v = e_@ID(); let m = v.len(); let f = |xs: &Vec<i64>| { let h = || m - xs.len() - 1; h() }; format!("{}", f(&v))"###,
    ),
    (
        "lengths_l",
        r###"#[derive(Clone)]
struct L_@ID { k: i64 }
impl L_@ID { fn len(&self) -> i64 { self.k } fn count(&self) -> i64 { self.k } }
fn e_@ID() -> Vec<i64> { vec![] }"###,
        r###"let v = vec![vec![1i64], vec![]]; let r: Vec<usize> = v.iter().map(|x| x.len().saturating_sub(1)).collect(); let w = v.iter().map(|x| x.len() - 1).max(); format!("{:?} {:?}", r, w)"###,
    ),
    (
        "signed_a",
        r###"#[derive(Debug, Clone)]
struct Q_@ID { n: i64 }
fn p1_@ID(a: i64, b: i64) -> Option<i64> { a.checked_sub(b) }
fn p2_@ID(a: &i32, b: &mut i32) -> i32 { *b = a.saturating_sub(*b); let t = b.checked_sub(3).unwrap(); t }
fn p3_@ID(a: usize) -> Option<usize> { a.checked_sub(1) }
fn p4_@ID(a: i64) -> impl Fn(i64) -> i64 { move |k| a.saturating_sub(k) }"###,
        r###"let x = 5usize; format!("{:?} {:?} {:?} {:?} {:?}", 5i64.checked_sub(7), (x as i64).checked_sub(7), (x as i32).saturating_sub(9), 5isize.saturating_sub(7), x.checked_sub(7))"###,
    ),
    (
        "signed_b",
        r###"#[derive(Debug, Clone)]
struct Q_@ID { n: i64 }
fn p1_@ID(a: i64, b: i64) -> Option<i64> { a.checked_sub(b) }
fn p2_@ID(a: &i32, b: &mut i32) -> i32 { *b = a.saturating_sub(*b); let t = b.checked_sub(3).unwrap(); t }
fn p3_@ID(a: usize) -> Option<usize> { a.checked_sub(1) }
fn p4_@ID(a: i64) -> impl Fn(i64) -> i64 { move |k| a.saturating_sub(k) }"###,
        r###"let mut b = 9; format!("{:?} {:?} {:?} {:?} {}", p1_@ID(1, 2), p2_@ID(&4, &mut b), p3_@ID(0), p3_@ID(4), p4_@ID(1)(4))"###,
    ),
    (
        "signed_c",
        r###"#[derive(Debug, Clone)]
struct Q_@ID { n: i64 }
fn p1_@ID(a: i64, b: i64) -> Option<i64> { a.checked_sub(b) }
fn p2_@ID(a: &i32, b: &mut i32) -> i32 { *b = a.saturating_sub(*b); let t = b.checked_sub(3).unwrap(); t }
fn p3_@ID(a: usize) -> Option<usize> { a.checked_sub(1) }
fn p4_@ID(a: i64) -> impl Fn(i64) -> i64 { move |k| a.saturating_sub(k) }"###,
        r###"let a: i64 = 3; let b = 3i32; let i: usize = 0; let f = |k: i64| k.checked_sub(9); let g = |k: i64| a.checked_sub(k); let c = a.checked_sub(5).unwrap(); let r = &a; let a = 3usize; format!("{:?} {:?} {:?} {:?} {:?} {} {:?} {:?}", b.checked_sub(4), i.checked_sub(1), f(1), g(9), a.checked_sub(4), c, r.checked_sub(4), 3i64.checked_sub(4i64))"###,
    ),
    (
        "signed_d",
        r###"#[derive(Debug, Clone)]
struct Q_@ID { n: i64 }
fn p1_@ID(a: i64, b: i64) -> Option<i64> { a.checked_sub(b) }
fn p2_@ID(a: &i32, b: &mut i32) -> i32 { *b = a.saturating_sub(*b); let t = b.checked_sub(3).unwrap(); t }
fn p3_@ID(a: usize) -> Option<usize> { a.checked_sub(1) }
fn p4_@ID(a: i64) -> impl Fn(i64) -> i64 { move |k| a.saturating_sub(k) }"###,
        r###"let a: i32 = i32::MIN; let b: i8 = -100; let c: i8 = 100; format!("{:?} {} {:?} {} {}", a.checked_sub(1), a.saturating_sub(1), b.checked_sub(100), b.saturating_sub(100), c.saturating_sub(-100))"###,
    ),
    (
        "signed_e",
        r###"#[derive(Debug, Clone)]
struct Q_@ID { n: i64 }
fn p1_@ID(a: i64, b: i64) -> Option<i64> { a.checked_sub(b) }
fn p2_@ID(a: &i32, b: &mut i32) -> i32 { *b = a.saturating_sub(*b); let t = b.checked_sub(3).unwrap(); t }
fn p3_@ID(a: usize) -> Option<usize> { a.checked_sub(1) }
fn p4_@ID(a: i64) -> impl Fn(i64) -> i64 { move |k| a.saturating_sub(k) }"###,
        r###"let v = vec![1i64, 5]; let t: Vec<i64> = v.iter().map(|x: &i64| x.saturating_sub(3)).collect(); let mut q = 2i64; let mut h = || { q = q.saturating_sub(5); q }; h(); h(); let mut w: i64 = 1; let r = &mut w; *r = r.saturating_sub(4); { let w = 1usize; let z = w.saturating_sub(4); q += z as i64; } format!("{:?} {q} {w}", t)"###,
    ),
    (
        "signed_f",
        r###"#[derive(Debug, Clone)]
struct Q_@ID { n: i64 }
fn p1_@ID(a: i64, b: i64) -> Option<i64> { a.checked_sub(b) }
fn p2_@ID(a: &i32, b: &mut i32) -> i32 { *b = a.saturating_sub(*b); let t = b.checked_sub(3).unwrap(); t }
fn p3_@ID(a: usize) -> Option<usize> { a.checked_sub(1) }
fn p4_@ID(a: i64) -> impl Fn(i64) -> i64 { move |k| a.saturating_sub(k) }"###,
        r###"let vs = vec![0i64, 1, -1, 7, -7, 3000000000, -3000000000]; let mut o = vec![]; for a in &vs { o.push((a.pow(2), a.pow(0), a.signum(), a.rem_euclid(5), a.rem_euclid(-5), a.abs_diff(3), a.abs_diff(-9))); } format!("{:?} {} {} {}", o, 2i64.pow(62), (-2i64).pow(63), i64::MAX.abs_diff(i64::MIN))"###,
    ),
    (
        "signed_g",
        r###"#[derive(Debug, Clone)]
struct Q_@ID { n: i64 }
fn p1_@ID(a: i64, b: i64) -> Option<i64> { a.checked_sub(b) }
fn p2_@ID(a: &i32, b: &mut i32) -> i32 { *b = a.saturating_sub(*b); let t = b.checked_sub(3).unwrap(); t }
fn p3_@ID(a: usize) -> Option<usize> { a.checked_sub(1) }
fn p4_@ID(a: i64) -> impl Fn(i64) -> i64 { move |k| a.saturating_sub(k) }"###,
        r###"let v = vec![3i64]; format!("{}", v[0].pow(40))"###,
    ),
    (
        "signed_h",
        r###"#[derive(Debug, Clone)]
struct Q_@ID { n: i64 }
fn p1_@ID(a: i64, b: i64) -> Option<i64> { a.checked_sub(b) }
fn p2_@ID(a: &i32, b: &mut i32) -> i32 { *b = a.saturating_sub(*b); let t = b.checked_sub(3).unwrap(); t }
fn p3_@ID(a: usize) -> Option<usize> { a.checked_sub(1) }
fn p4_@ID(a: i64) -> impl Fn(i64) -> i64 { move |k| a.saturating_sub(k) }"###,
        r###"let v = vec![0i64]; format!("{}", v[0].rem_euclid(v[0]))"###,
    ),
    (
        "signed_i",
        r###"#[derive(Debug, Clone)]
struct Q_@ID { n: i64 }
fn p1_@ID(a: i64, b: i64) -> Option<i64> { a.checked_sub(b) }
fn p2_@ID(a: &i32, b: &mut i32) -> i32 { *b = a.saturating_sub(*b); let t = b.checked_sub(3).unwrap(); t }
fn p3_@ID(a: usize) -> Option<usize> { a.checked_sub(1) }
fn p4_@ID(a: i64) -> impl Fn(i64) -> i64 { move |k| a.saturating_sub(k) }"###,
        r###"let v = vec![i64::MIN, -1]; format!("{}", v[0].rem_euclid(v[1]))"###,
    ),
    (
        "signed_j",
        r###"#[derive(Debug, Clone)]
struct Q_@ID { n: i64 }
fn p1_@ID(a: i64, b: i64) -> Option<i64> { a.checked_sub(b) }
fn p2_@ID(a: &i32, b: &mut i32) -> i32 { *b = a.saturating_sub(*b); let t = b.checked_sub(3).unwrap(); t }
fn p3_@ID(a: usize) -> Option<usize> { a.checked_sub(1) }
fn p4_@ID(a: i64) -> impl Fn(i64) -> i64 { move |k| a.saturating_sub(k) }"###,
        r###"let vs = vec![0.0f64, -0.0, 1.5, -2.5, f64::NAN, f64::INFINITY, f64::NEG_INFINITY]; let mut o = vec![]; for a in &vs { o.push((a.powi(2), a.powi(-1), a.powi(3), a.powf(0.5), a.powf(2.0), a.signum(), a.rem_euclid(2.0))); } format!("{:?} {} {}", o, 2.0f64.powf(0.5), 10f64.powi(3))"###,
    ),
    (
        "signed_k",
        r###"#[derive(Debug, Clone)]
struct Q_@ID { n: i64 }
fn p1_@ID(a: i64, b: i64) -> Option<i64> { a.checked_sub(b) }
fn p2_@ID(a: &i32, b: &mut i32) -> i32 { *b = a.saturating_sub(*b); let t = b.checked_sub(3).unwrap(); t }
fn p3_@ID(a: usize) -> Option<usize> { a.checked_sub(1) }
fn p4_@ID(a: i64) -> impl Fn(i64) -> i64 { move |k| a.saturating_sub(k) }"###,
        r###"format!("{} {}", 18446744073709551615u64.pow(1), 18446744073709551615u64.rem_euclid(10))"###,
    ),
    (
        "for_pattern_a",
        r###"#[derive(Debug, Clone)]
struct Pt_@ID(i64, i64);
#[derive(Debug, Clone)]
struct Rw_@ID { cells: Vec<Pt_@ID>, tag: (String, i64) }
fn mkrw_@ID() -> Vec<Rw_@ID> { vec![Rw_@ID { cells: vec![Pt_@ID(1, 2), Pt_@ID(3, 4)], tag: ("a".into(), 1) }, Rw_@ID { cells: vec![Pt_@ID(5, 6)], tag: ("b".into(), 2) }] }
fn bmp_@ID(k: &mut i64) { *k += 100; }
fn swap_all_@ID(v: &mut Vec<(i64, i64)>) { for (a, b) in v.iter_mut() { std::mem::swap(a, b); } for (a, _) in v { *a *= 2; } }"###,
        r###"let mut v = vec![(1i64, 2i64), (3, 4)]; for (a, b) in v.iter_mut() { *a += *b; *b = 0; bmp_@ID(a); } for (a, b) in &mut v { *b += *a; } for (i, (a, b)) in v.iter_mut().enumerate() { *a = i as i64; *b -= 1; } swap_all_@ID(&mut v); for (_, b) in v[1..].iter_mut() { *b = 77; } format!("{:?}", v)"###,
    ),
    (
        "for_pattern_b",
        r###"#[derive(Debug, Clone)]
struct Pt_@ID(i64, i64);
#[derive(Debug, Clone)]
struct Rw_@ID { cells: Vec<Pt_@ID>, tag: (String, i64) }
fn mkrw_@ID() -> Vec<Rw_@ID> { vec![Rw_@ID { cells: vec![Pt_@ID(1, 2), Pt_@ID(3, 4)], tag: ("a".into(), 1) }, Rw_@ID { cells: vec![Pt_@ID(5, 6)], tag: ("b".into(), 2) }] }
fn bmp_@ID(k: &mut i64) { *k += 100; }
fn swap_all_@ID(v: &mut Vec<(i64, i64)>) { for (a, b) in v.iter_mut() { std::mem::swap(a, b); } for (a, _) in v { *a *= 2; } }"###,
        r###"let mut r = mkrw_@ID(); for Rw_@ID { cells, tag: (name, n) } in r.iter_mut() { for Pt_@ID(x, y) in cells.iter_mut() { *x += *n; if *y == 4 { continue; } *y = 0; } cells.push(Pt_@ID(9, 9)); name.push('!'); *n += cells.len() as i64; } format!("{:?}", r)"###,
    ),
    (
        "for_pattern_c",
        r###"#[derive(Debug, Clone)]
struct Pt_@ID(i64, i64);
#[derive(Debug, Clone)]
struct Rw_@ID { cells: Vec<Pt_@ID>, tag: (String, i64) }
fn mkrw_@ID() -> Vec<Rw_@ID> { vec![Rw_@ID { cells: vec![Pt_@ID(1, 2), Pt_@ID(3, 4)], tag: ("a".into(), 1) }, Rw_@ID { cells: vec![Pt_@ID(5, 6)], tag: ("b".into(), 2) }] }
fn bmp_@ID(k: &mut i64) { *k += 100; }
fn swap_all_@ID(v: &mut Vec<(i64, i64)>) { for (a, b) in v.iter_mut() { std::mem::swap(a, b); } for (a, _) in v { *a *= 2; } }"###,
        r###"let mut v = vec![(1i64, "x".to_string()), (2, "y".to_string())]; let mut f = |k: i64| { 'o: for (n, s) in v.iter_mut() { for _ in 0..2 { if *n > 1 { break 'o; } *n += k; s.push('z'); } } }; f(0); f(5); let mut seen = vec![]; for &mut (n, _) in v.iter_mut() { seen.push(n); } for (v, w) in v.iter_mut() { *v += 1; w.push('w'); } format!("{:?} {:?}", v, seen)"###,
    ),
    (
        "for_pattern_d",
        r###"#[derive(Debug, Clone)]
struct Pt_@ID(i64, i64);
#[derive(Debug, Clone)]
struct Rw_@ID { cells: Vec<Pt_@ID>, tag: (String, i64) }
fn mkrw_@ID() -> Vec<Rw_@ID> { vec![Rw_@ID { cells: vec![Pt_@ID(1, 2), Pt_@ID(3, 4)], tag: ("a".into(), 1) }, Rw_@ID { cells: vec![Pt_@ID(5, 6)], tag: ("b".into(), 2) }] }
fn bmp_@ID(k: &mut i64) { *k += 100; }
fn swap_all_@ID(v: &mut Vec<(i64, i64)>) { for (a, b) in v.iter_mut() { std::mem::swap(a, b); } for (a, _) in v { *a *= 2; } }"###,
        r###"let mut v = vec![[1i64, 2, 3], [4, 5, 6]]; for [a, .., c] in v.iter_mut() { std::mem::swap(a, c); } let mut w = vec![(1i64, 2i64)]; for &mut (a, b) in w.iter_mut() { let _ = a + b; } for &mut (ref mut a, b) in w.iter_mut() { *a += b; } let mut ps = vec![(Some(1i64), 2i64)]; for (o, k) in ps.iter_mut() { if let Some(x) = o { *x += *k; } *k = 5; if let Some(x) = o.take() { *o = Some(x * 2); } } for p @ (_, _) in ps.iter_mut() { p.1 += 1; } format!("{:?} {:?} {:?}", v, w, ps)"###,
    ),
    (
        "for_pattern_e",
        r###"#[derive(Debug, Clone)]
struct Pt_@ID(i64, i64);
#[derive(Debug, Clone)]
struct Rw_@ID { cells: Vec<Pt_@ID>, tag: (String, i64) }
fn mkrw_@ID() -> Vec<Rw_@ID> { vec![Rw_@ID { cells: vec![Pt_@ID(1, 2), Pt_@ID(3, 4)], tag: ("a".into(), 1) }, Rw_@ID { cells: vec![Pt_@ID(5, 6)], tag: ("b".into(), 2) }] }
fn bmp_@ID(k: &mut i64) { *k += 100; }
fn swap_all_@ID(v: &mut Vec<(i64, i64)>) { for (a, b) in v.iter_mut() { std::mem::swap(a, b); } for (a, _) in v { *a *= 2; } }"###,
        r###"let mut m = vec![(1i64, vec![1i64])]; for (a, xs) in m.iter_mut() { let mut g = || { *a += 1; xs.push(*a); }; g(); g(); let r = &mut *xs; r[0] = 9; if *a > 0 { let a = 4; xs.push(a); } } format!("{:?}", m)"###,
    ),
    (
        "float_literals_a",
        r###""###,
        r###"let a = 10f64 / 4f64; let b = -3f64; let c = 7f32; format!("{a} {b} {:?} {:?}", c / 2f32, 1f64.max(-0f64))"###,
    ),
    (
        "float_literals_b",
        r###""###,
        r###"let t = (3f64, 4); match t.0 { x if x > 2f64 => format!("{:?} {:?}", x, t), _ => String::new() }"###,
    ),
    (
        "lengths2_a",
        r###"struct M_@ID { n: i64, xs: Vec<i64> }
impl M_@ID { fn len(&mut self) -> i64 { self.n += 1; self.n } fn count(&mut self) -> i64 { self.n -= 1; self.n } fn pow(&self, k: i64) -> i64 { self.n + k } fn checked_sub(&mut self, k: i64) -> i64 { self.n -= k; self.n } }
fn z_@ID(v: &Vec<i64>) -> usize { v.len() - 1 }
fn w_@ID(v: &mut Vec<i64>) -> usize { let n = v.len(); v.push(1); n - 1 }"###,
        r###"let mut m = M_@ID { n: 0, xs: vec![1] }; let a = m.len() - 5; let b = m.xs.len() - 1; let mut f = || m.count() - 9; let c = f(); let n = m.len(); let d = n - 7; let e = m.pow(3) + 2i64.pow(3); let g = m.checked_sub(5); format!("{a} {b} {c} {d} {e} {g} {}", z_@ID(&m.xs))"###,
    ),
    (
        "lengths2_b",
        r###"struct M_@ID { n: i64, xs: Vec<i64> }
impl M_@ID { fn len(&mut self) -> i64 { self.n += 1; self.n } fn count(&mut self) -> i64 { self.n -= 1; self.n } fn pow(&self, k: i64) -> i64 { self.n + k } fn checked_sub(&mut self, k: i64) -> i64 { self.n -= k; self.n } }
fn z_@ID(v: &Vec<i64>) -> usize { v.len() - 1 }
fn w_@ID(v: &mut Vec<i64>) -> usize { let n = v.len(); v.push(1); n - 1 }"###,
        r###"let v = vec![]; format!("{}", z_@ID(&v))"###,
    ),
    (
        "lengths2_c",
        r###"struct M_@ID { n: i64, xs: Vec<i64> }
impl M_@ID { fn len(&mut self) -> i64 { self.n += 1; self.n } fn count(&mut self) -> i64 { self.n -= 1; self.n } fn pow(&self, k: i64) -> i64 { self.n + k } fn checked_sub(&mut self, k: i64) -> i64 { self.n -= k; self.n } }
fn z_@ID(v: &Vec<i64>) -> usize { v.len() - 1 }
fn w_@ID(v: &mut Vec<i64>) -> usize { let n = v.len(); v.push(1); n - 1 }"###,
        r###"let mut v = vec![]; format!("{}", w_@ID(&mut v))"###,
    ),
    (
        "lengths2_d",
        r###"struct M_@ID { n: i64, xs: Vec<i64> }
impl M_@ID { fn len(&mut self) -> i64 { self.n += 1; self.n } fn count(&mut self) -> i64 { self.n -= 1; self.n } fn pow(&self, k: i64) -> i64 { self.n + k } fn checked_sub(&mut self, k: i64) -> i64 { self.n -= k; self.n } }
fn z_@ID(v: &Vec<i64>) -> usize { v.len() - 1 }
fn w_@ID(v: &mut Vec<i64>) -> usize { let n = v.len(); v.push(1); n - 1 }"###,
        r###"let m = M_@ID { n: 0, xs: vec![] }; let mut ms = vec![m]; let mut f = || ms[0].xs.len() - 1; format!("{}", f())"###,
    ),
    (
        "lengths2_e",
        r###"struct M_@ID { n: i64, xs: Vec<i64> }
impl M_@ID { fn len(&mut self) -> i64 { self.n += 1; self.n } fn count(&mut self) -> i64 { self.n -= 1; self.n } fn pow(&self, k: i64) -> i64 { self.n + k } fn checked_sub(&mut self, k: i64) -> i64 { self.n -= k; self.n } }
fn z_@ID(v: &Vec<i64>) -> usize { v.len() - 1 }
fn w_@ID(v: &mut Vec<i64>) -> usize { let n = v.len(); v.push(1); n - 1 }"###,
        r###"let mut v = vec![(1i64, vec![1i64])]; let mut o = vec![]; for (a, xs) in v.iter_mut() { let last = xs.len() - 1; xs[last] += *a; let mut i = xs.len(); while i > 0 { i -= 1; o.push(i); } } format!("{:?} {:?}", v, o)"###,
    ),
    (
        "lengths2_f",
        r###"struct M_@ID { n: i64, xs: Vec<i64> }
impl M_@ID { fn len(&mut self) -> i64 { self.n += 1; self.n } fn count(&mut self) -> i64 { self.n -= 1; self.n } fn pow(&self, k: i64) -> i64 { self.n + k } fn checked_sub(&mut self, k: i64) -> i64 { self.n -= k; self.n } }
fn z_@ID(v: &Vec<i64>) -> usize { v.len() - 1 }
fn w_@ID(v: &mut Vec<i64>) -> usize { let n = v.len(); v.push(1); n - 1 }"###,
        r###"let v = vec![1, 2]; let mut n = v.len(); let mut f = || { n -= 1; n }; f(); f(); format!("{}", f())"###,
    ),
    (
        "lengths2_g",
        r###"struct M_@ID { n: i64, xs: Vec<i64> }
impl M_@ID { fn len(&mut self) -> i64 { self.n += 1; self.n } fn count(&mut self) -> i64 { self.n -= 1; self.n } fn pow(&self, k: i64) -> i64 { self.n + k } fn checked_sub(&mut self, k: i64) -> i64 { self.n -= k; self.n } }
fn z_@ID(v: &Vec<i64>) -> usize { v.len() - 1 }
fn w_@ID(v: &mut Vec<i64>) -> usize { let n = v.len(); v.push(1); n - 1 }"###,
        r###"let v = vec![1, 2]; let n = if v.is_empty() { 0 } else { v.len() - 1 }; let (a, b) = (v.len(), 1); let q = v.iter().map(|x: &i64| x.checked_sub(5)).collect::<Vec<_>>(); let k = a - b; format!("{n} {k} {:?}", q)"###,
    ),
    (
        "deref_arg_a",
        r###""###,
        r###"let mut n = 1i64; let mut f1 = |x: &mut i64| { let mut f2 = |mut x: i64| { x = 42; x }; f2(*x) }; let k = f1(&mut n); format!("{n} {k}")"###,
    ),
    (
        "deref_arg_b",
        r###""###,
        r###"let mut n = 1i64; let r = &mut n; let mut f2 = |mut x: i64| { x += 42; x }; let k = f2(*r); format!("{n} {k}")"###,
    ),
    (
        "deref_arg_c",
        r###"fn h_@ID(x: &mut i64) -> i64 { let f = |mut y: i64| { y += 5; y }; f(*x) + f((*x)) }"###,
        r###"let mut n = 1i64; let k = h_@ID(&mut n); format!("{n} {k}")"###,
    ),
    (
        "deref_arg_d",
        r###""###,
        r###"let mut n = 1i64; let mut f1 = |x: &mut i64| { let mut f2 = |mut x: i64| { let mut f3 = || { x = 42; }; f3(); x }; f2(*x) + f2((*x)) }; let k = f1(&mut n); format!("{n} {k}")"###,
    ),
    (
        "deref_arg_e",
        r###""###,
        r###"let mut v = vec![1i64]; let mut f2 = |mut x: i64| { x += 1; x }; let mut t = 0; for x in v.iter_mut() { t += f2(*x); } let f3 = |mut o: Option<i64>| { o.take() }; let mut o = Some(4); let p = &mut o; let q = f3(*p); format!("{:?} {t} {:?} {:?}", v, o, q)"###,
    ),
    (
        "deref_arg_f",
        r###""###,
        r###"let mut n = 1i64; let mut f1 = |x: &mut i64| { let mut f2 = |y: &mut i64| { *y += 1; }; f2(x); f2(&mut *x); }; f1(&mut n); let mut g = |k: &mut i64| { let mut j = |mut x: i64| { x += 1; x }; *k += j(*k); }; g(&mut n); format!("{n}")"###,
    ),
    (
        "deref_arg_g",
        r###""###,
        r###"let n = 1i64; let mut f2 = |mut x: i64| { x += 1; x }; let a = f2(n); let b = f2(n); let m = 3i64; let mut m2 = m; let c = f2(m2); m2 += 1; let r = &m2; let d = f2(*r); format!("{n} {a} {b} {c} {d} {m2}")"###,
    ),
];
