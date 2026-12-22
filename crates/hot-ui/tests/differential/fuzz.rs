//! Random programs: a type-tracking generator of nested blocks, loops, closures and patterns
//! over a tiny pool of names, so that roots, aliases, receivers, parameters and loop variables
//! shadow each other all the time. Every scope logs what it can see before it ends. rustc
//! drops the programs the borrow checker refuses.

use super::gen::{case_id, op_text, Access, Case, Kind, Rng, OPS};

const NAMES: [&str; 5] = ["a", "b", "r", "s", "x"];
const KINDS: [Kind; 11] = [
    Kind::Int,
    Kind::Int,
    Kind::Vec,
    Kind::Str,
    Kind::Opt,
    Kind::Strct,
    Kind::OptS,
    Kind::VecS,
    Kind::Float,
    Kind::OptOpt,
    Kind::Enm,
];

#[derive(Clone)]
struct Var {
    name: &'static str,
    kind: Kind,
    /// Bound to a `&mut` of the kind rather than a value.
    by_ref: bool,
}

struct Fuzz {
    rng: Rng,
    /// Innermost last; a later variable shadows an earlier one of its name.
    vars: Vec<Var>,
    /// Statements left to generate.
    budget: usize,
    closures: usize,
    loops: usize,
}

impl Fuzz {
    fn visible(&self) -> Vec<Var> {
        let mut out: Vec<Var> = Vec::new();
        for v in self.vars.iter().rev() {
            if !out.iter().any(|o| o.name == v.name) {
                out.push(v.clone());
            }
        }
        out
    }

    fn name(&mut self) -> &'static str {
        NAMES[self.rng.below(NAMES.len())]
    }

    fn kind(&mut self) -> Kind {
        KINDS[self.rng.below(KINDS.len())]
    }

    fn var(&mut self) -> Option<Var> {
        let v = self.visible();
        (!v.is_empty()).then(|| v[self.rng.below(v.len())].clone())
    }

    /// A place below `v`: its text and kind.
    fn place(&mut self, v: &Var) -> (String, Kind) {
        let whole = if v.by_ref {
            format!("*{}", v.name)
        } else {
            v.name.to_string()
        };
        let n = v.name;
        let s_part = |rng: &mut Rng, base: String| match rng.below(4) {
            0 => (format!("{base}.n"), Kind::Int),
            1 => (format!("{base}.xs"), Kind::Vec),
            2 => (format!("{base}.name"), Kind::Str),
            _ => (format!("{base}.o"), Kind::Opt),
        };
        if self.rng.below(5) < 2 {
            return (whole, v.kind);
        }
        match v.kind {
            Kind::Vec => (format!("{n}[0]"), Kind::Int),
            Kind::Strct => s_part(&mut self.rng, n.to_string()),
            Kind::VecS if self.rng.below(2) == 0 => (format!("{n}[0]"), Kind::Strct),
            Kind::VecS => s_part(&mut self.rng, format!("{n}[0]")),
            _ => (whole, v.kind),
        }
    }

    fn op(&mut self, p: &str, k: Kind) -> String {
        let ops: Vec<_> = OPS
            .iter()
            // Every use of this one fails the same way: see its cases in the `mut` part.
            .filter(|o| o.kind == k && o.name != "call_typed_self")
            .collect();
        let op = ops[self.rng.below(ops.len())];
        let a = match p.strip_prefix('*') {
            Some(r) => Access::reference(r),
            None => Access::direct(p),
        };
        // Its own scope: some ops bind helper names.
        format!("{{ {} }}", op_text(op, &a, "", "1").replace('\n', " "))
    }

    /// An `i64` expression over what is visible.
    fn int(&mut self) -> String {
        let Some(v) = self.var() else {
            return "3".into();
        };
        let (p, k) = self.place(&v);
        match k {
            Kind::Int => match self.rng.below(4) {
                0 => format!("({p} + 1)"),
                1 => format!("({p} % 7 * 2)"),
                2 => format!("{{ let t = {p}; t - 1 }}"),
                _ => format!("({p})"),
            },
            Kind::Strct => format!("({p}).total()"),
            Kind::Vec => format!("({p}).iter().sum::<i64>()"),
            Kind::Opt => format!("({p}).unwrap_or(4)"),
            _ => format!("({})", k.metric(&format!("({p})"))),
        }
    }

    /// A visible place of kind `k`, when one is found in a few tries.
    fn place_of(&mut self, k: Kind) -> Option<String> {
        (0..12).find_map(|_| {
            let v = self.var()?;
            let (p, pk) = self.place(&v);
            (pk == k).then_some(p)
        })
    }

    /// Statements in a scope of their own, over the variables `bind` adds.
    fn scope(&mut self, depth: usize, bind: &[Var]) -> String {
        let mark = self.vars.len();
        self.vars.extend_from_slice(bind);
        let n = 1 + self.rng.below(3);
        let mut out = String::new();
        for _ in 0..n {
            out.push_str(&self.stmt(depth));
        }
        // Log what this scope can see and changed or bound.
        for v in self.visible() {
            if self.rng.below(3) == 0 {
                out.push_str(&format!("log.push(format!(\"{{:?}}\", {}));\n", v.name));
            }
        }
        self.vars.truncate(mark);
        out
    }

    fn new_value(&mut self) -> String {
        let name = self.name();
        // A copy of a visible value, or a fresh one.
        let (init, kind) = match self.var() {
            Some(v) if self.rng.below(3) == 0 => {
                let (p, k) = self.place(&v);
                (format!("({p}).clone()"), k)
            }
            _ => {
                let k = self.kind();
                (k.init(1 + self.rng.below(9) as i64), k)
            }
        };
        self.vars.push(Var {
            name,
            kind,
            by_ref: false,
        });
        format!("let mut {name}: {} = {init};\n", kind.ty())
    }

    fn stmt(&mut self, depth: usize) -> String {
        self.budget = self.budget.saturating_sub(1);
        let Some(v) = self.var() else {
            return self.new_value();
        };
        let (p, k) = self.place(&v);
        let choice = if depth >= 3 || self.budget == 0 {
            self.rng.below(9)
        } else {
            self.rng.below(34)
        };
        let name = self.name();
        let bound = |kind: Kind, by_ref: bool| Var { name, kind, by_ref };
        match choice {
            0 | 1 => self.new_value(),
            2 | 3 => {
                self.vars.push(bound(k, true));
                format!("let {name} = &mut {p};\n")
            }
            4..=8 => format!("{}\n", self.op(&p, k)),
            9 | 10 => format!("{{\n{}}}\n", self.scope(depth + 1, &[])),
            11 => {
                self.loops += 1;
                let body = self.scope(depth + 1, &[bound(Kind::Int, false)]);
                self.loops -= 1;
                let mutable = if self.rng.below(2) == 0 { "mut " } else { "" };
                format!("for {mutable}{name} in 0..2i64 {{\n{body}}}\n")
            }
            12 | 13 => {
                let el = match k {
                    Kind::Vec => Kind::Int,
                    Kind::VecS => Kind::Strct,
                    _ => return format!("{}\n", self.op(&p, k)),
                };
                self.loops += 1;
                let body = self.scope(depth + 1, &[bound(el, true)]);
                self.loops -= 1;
                let leave =
                    ["", "if ex > 20 { break; }\n", "break;\n", "continue;\n"][self.rng.below(4)];
                let head = if self.rng.below(2) == 0 {
                    format!("({p}).iter_mut()")
                } else {
                    format!("&mut {p}")
                };
                format!("for {name} in {head} {{\n{body}{leave}}}\n")
            }
            14 | 15 => {
                let inner = match k {
                    Kind::Opt => Kind::Int,
                    Kind::OptS => Kind::Strct,
                    _ => return format!("{}\n", self.op(&p, k)),
                };
                let by_ref = self.rng.below(3) > 0;
                let body = self.scope(depth + 1, &[bound(inner, by_ref)]);
                let other = self.scope(depth + 1, &[]);
                if by_ref {
                    format!("if let Some({name}) = &mut {p} {{\n{body}}} else {{\n{other}}}\n")
                } else {
                    format!(
                        "if let Some(mut {name}) = ({p}).clone() {{\n{body}}} else {{\n{other}}}\n"
                    )
                }
            }
            16 => {
                if k != Kind::Strct {
                    return format!("{}\n", self.op(&p, k));
                }
                let second = NAMES[(NAMES.iter().position(|n| *n == name).unwrap_or(0) + 1) % 5];
                let other = Var {
                    name: second,
                    kind: Kind::Vec,
                    by_ref: true,
                };
                let body = self.scope(depth + 1, &[bound(Kind::Int, true), other]);
                format!(
                    "match &mut {p} {{\nS {{ n: {name}, xs: {second}, .. }} => {{\n{body}}}\n}}\n"
                )
            }
            17 | 18 => {
                self.closures += 1;
                let f = format!("f{}", self.closures);
                let body = self.scope(depth + 1, &[]);
                let calls = if self.rng.below(2) == 0 {
                    format!("{f}();\n")
                } else {
                    format!("{f}();\n{f}();\n")
                };
                format!("let mut {f} = || {{\n{body}}};\n{calls}")
            }
            19 => {
                self.closures += 1;
                let f = format!("f{}", self.closures);
                // A `move` closure returns its log: the function's own is out of reach.
                let body = self.scope(depth + 1, &[]);
                format!(
                    "let mut {f} = move || -> Vec<String> {{\nlet mut log: Vec<String> = Vec::new();\n{body}log.push(format!(\"{{ex}}\"));\nlog\n}};\nlet l1 = {f}();\nlet l2 = {f}();\nlog.push(l1.join(\"/\"));\nlog.push(l2.join(\"/\"));\n"
                )
            }
            20 | 21 => {
                self.closures += 1;
                let f = format!("f{}", self.closures);
                let by_ref = self.rng.below(3) > 0;
                let body = self.scope(depth + 1, &[bound(k, by_ref)]);
                if by_ref {
                    format!(
                        "let mut {f} = |{name}: &mut {}| {{\n{body}}};\n{f}(&mut {p});\n",
                        k.ty()
                    )
                } else {
                    format!(
                        "let mut {f} = |mut {name}: {}| {{\n{body}}};\n{f}(({p}).clone());\n",
                        k.ty()
                    )
                }
            }
            22 => {
                let body = self.scope(depth + 1, &[bound(k, true)]);
                format!("{}(&mut {p}, |{name}| {{\n{body}}});\n", k.apply())
            }
            24 | 25 => {
                let rhs = self.int();
                match self.place_of(Kind::Int) {
                    Some(t) if self.rng.below(2) == 0 => format!("{t} = {rhs};\n"),
                    Some(t) => format!("{t} += {rhs};\n"),
                    None => format!("ex += {rhs};\n"),
                }
            }
            26 | 27 => match (self.place_of(k), self.rng.below(3)) {
                (Some(q), 0) => format!("std::mem::swap(&mut {p}, &mut {q});\n"),
                (Some(q), 1) => format!("{p} = std::mem::take(&mut {q});\n"),
                (Some(q), _) => format!("{p} = ({q}).clone();\n"),
                _ => format!("{}\n", self.op(&p, k)),
            },
            28 => match (self.place_of(Kind::Int), self.place_of(Kind::Int)) {
                (Some(a), Some(b)) => format!("ex += two(&mut {a}, &mut {b});\n"),
                _ => String::new(),
            },
            29 => {
                let el = match k {
                    Kind::Vec => Kind::Int,
                    Kind::VecS => Kind::Strct,
                    _ => return format!("{}\n", self.op(&p, k)),
                };
                let body = self.scope(depth + 1, &[bound(el, false)]);
                // The body may push: stop after a few rounds.
                self.closures += 1;
                let lim = format!("n{}", self.closures);
                format!("let mut {lim} = 0;\nwhile let Some(mut {name}) = ({p}).pop() {{\n{lim} += 1;\nif {lim} > 4 {{ break; }}\n{body}}}\n")
            }
            30 => {
                let (pat, el) = match k {
                    Kind::Vec => (format!("[.., {name}]"), Kind::Int),
                    Kind::VecS => (format!("[{name}, ..]"), Kind::Strct),
                    Kind::Enm => {
                        let body = self.scope(depth + 1, &[bound(Kind::Vec, true)]);
                        return format!("if let E::D(_, {name}) = &mut {p} {{\n{body}}}\n");
                    }
                    Kind::OptOpt => {
                        let body = self.scope(depth + 1, &[bound(Kind::Opt, true)]);
                        return format!("if let Some({name}) = &mut {p} {{\n{body}}}\n");
                    }
                    _ => return format!("{}\n", self.op(&p, k)),
                };
                let body = self.scope(depth + 1, &[bound(el, true)]);
                format!("if let {pat} = &mut ({p})[..] {{\n{body}}}\n")
            }
            31 => {
                // A block's value, computed over the shadowed names.
                let body = self.scope(depth + 1, &[]);
                let value = self.int();
                self.vars.push(bound(Kind::Int, false));
                format!("let mut {name}: i64 = {{\n{body}{value}\n}};\n")
            }
            32 => {
                self.closures += 1;
                let f = format!("f{}", self.closures);
                let mark = self.vars.len();
                self.vars.push(bound(Kind::Int, false));
                let value = self.int();
                let body = self.scope(depth + 1, &[]);
                self.vars.truncate(mark);
                let arg = self.int();
                format!(
                    "let mut {f} = |mut {name}: i64| -> i64 {{\n{body}{value}\n}};\nex += {f}({arg});\nlet n9 = {f}(2);\nex += n9;\n"
                )
            }
            33 => {
                let key = self.int();
                let body = self.scope(depth + 1, &[bound(Kind::Int, false)]);
                let other = self.scope(depth + 1, &[]);
                format!(
                    "match {key} {{\n0 | 2 => {{\n{other}}}\nmut {name} if {name} > 5 => {{\n{body}}}\n_ => {{}}\n}}\n"
                )
            }
            _ => {
                let body = self.scope(depth + 1, &[]);
                format!("if ex % 2 == 0 {{\n{body}}}\n")
            }
        }
    }
}

/// `n` random programs.
pub fn all(n: usize, seed: u64) -> Vec<Case> {
    (0..n)
        .map(|k| {
            let mut f = Fuzz {
                rng: Rng::new(seed.wrapping_add(k as u64 * 7919)),
                vars: Vec::new(),
                budget: 12,
                closures: 0,
                loops: 0,
            };
            let mut body = String::new();
            for _ in 0..2 {
                body.push_str(&f.new_value());
            }
            while f.budget > 0 {
                body.push_str(&f.stmt(0));
            }
            for v in f.visible() {
                body.push_str(&format!("log.push(format!(\"{{:?}}\", {}));\n", v.name));
            }
            let source = format!(
                "pub fn case_@ID() -> String {{\nlet mut ex: i64 = 0;\nlet mut log: Vec<String> = Vec::new();\n{}format!(\"{{:?}}\", (ex, log))\n}}\n",
                body.replace("@EX", "ex")
            );
            // The id covers the program: another generator version gives other ids.
            let id = case_id(&source);
            Case {
                source: source.replace("@ID", &id),
                desc: format!("fuzz seed={k}"),
                id,
            }
        })
        .collect()
}
