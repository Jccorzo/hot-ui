//! Families of cases that do not fit the `&mut` dimensions of `gen.rs`: each family is a small
//! template with named slots, crossed in full (or sampled when large).
//!
//! - `args`: two `&mut` arguments in one call;
//! - `order`: evaluation order of arguments, receivers, indexes and operands with effects;
//! - `clos`: closures as data (stored, returned, passed down, captured by closures);
//! - `small`: the smallest cases of causes found by the rest;
//! - `ints`: integer arithmetic, casts and methods over the integer types.

use super::gen::{case_id, Case, Rng};

/// A program: helper items and the statements of the case, whose last line is the value's
/// expression. `@ID` is the case id.
struct Prog {
    desc: String,
    items: String,
    body: String,
}

fn case(p: Prog) -> Case {
    let id = case_id(&p.desc);
    let mut source = String::new();
    if !p.items.is_empty() {
        source.push_str(&p.items);
        source.push('\n');
    }
    source.push_str(&format!("pub fn case_@ID() -> String {{\n{}\n}}\n", p.body));
    Case {
        source: source.replace("@ID", &id),
        id,
        desc: p.desc,
    }
}

/// Where a family's statements run.
const PLACES: &[(&str, &str)] = &[
    ("straight", "@S"),
    ("closure", "let mut cl = || {\n@S\n};\ncl();"),
    ("closure_twice", "let mut cl = || {\n@S\n};\ncl();\ncl();"),
    (
        "two_deep",
        "let mut cl = || {\nlet mut dl = || {\n@S\n};\ndl();\n};\ncl();",
    ),
    ("loop", "for _k in 0..2 {\n@S\n}"),
    ("for_each", "(0..2).for_each(|_| {\n@S\n});"),
];

fn within(place: &str, stmt: &str) -> String {
    place.replace("@S", stmt)
}

// ---------------------------------------------------------------------------------------------

fn args(out: &mut Vec<Case>) {
    // name, declarations, first place, second place, what to print
    let pairs: &[(&str, &str, &str, &str, &str)] = &[
        (
            "locals",
            "let mut a = 1i64;\nlet mut b = 10i64;",
            "a",
            "b",
            "a, b",
        ),
        (
            "fields",
            "let mut s = mk_s(3);\nlet mut p = (1i64, 2i64);",
            "s.n",
            "p.1",
            "s, p",
        ),
        ("same_struct", "let mut w = mk_w();", "w.k", "w.s.n", "w"),
        ("tuple", "let mut t = (1i64, mk_s(2));", "t.0", "t.1.n", "t"),
        (
            "local_elem",
            "let mut a = 1i64;\nlet mut v = vec![4i64, 5, 6];\nlet mut i = 1usize;",
            "a",
            "v[i]",
            "a, v, i",
        ),
        (
            "elem_local",
            "let mut a = 1i64;\nlet mut v = vec![4i64, 5, 6];\nlet mut i = 1usize;",
            "v[i]",
            "a",
            "a, v, i",
        ),
        ("field_elem", "let mut s = mk_s(3);", "s.n", "s.xs[1]", "s"),
        (
            "two_lists",
            "let mut v = vec![1i64, 2];\nlet mut u = vec![3i64, 4];",
            "v[0]",
            "u[1]",
            "v, u",
        ),
        (
            "struct_elem",
            "let mut w = mk_w();",
            "w.s.n",
            "w.ss[1].n",
            "w",
        ),
        (
            "payload",
            "let mut os = Some(mk_s(4));\nlet mut a = 1i64;",
            "os.as_mut().unwrap().n",
            "a",
            "os, a",
        ),
        (
            "ranged",
            "let mut v = vec![1i64, 2, 3];\nlet mut a = 1i64;",
            "v[1..][1]",
            "a",
            "v, a",
        ),
    ];
    // name, items, setup, call: @A and @B are `&mut` expressions, @C a counter place
    let calls: &[(&str, &str, &str, &str)] = &[
        ("fn", "", "", "ex += two(@A, @B);"),
        ("fn_fwd", "fn fwd_@ID(p: &mut i64, q: &mut i64) -> i64 { two(q, p) * 2 + two(p, q) }", "", "ex += fwd_@ID(@A, @B);"),
        ("fn_swap", "", "", "std::mem::swap(@A, @B);"),
        ("fn_swap_params", "fn sw_@ID(p: &mut i64, q: &mut i64) { std::mem::swap(p, q); *p += 1; }", "", "sw_@ID(@A, @B);"),
        ("fn_read_write", "fn rw_@ID(p: &mut i64, q: &mut i64) { let t = *p; *p = *q * 2; *q = t; }", "", "rw_@ID(@A, @B);"),
        ("fn_mixed", "fn mx_@ID(p: &mut i64, mut k: i64, q: &mut i64) -> i64 { k += 1; *p += k; *q += k; k }", "", "ex += mx_@ID(@A, 5, @B);"),
        ("closure", "", "let mut f = |p: &mut i64, q: &mut i64| { *p += 2; *q *= 3; };", "f(@A, @B);"),
        ("closure_hof", "fn hof_@ID(p: &mut i64, q: &mut i64, mut f: impl FnMut(&mut i64, &mut i64)) { f(p, q); f(q, p); }", "", "hof_@ID(@A, @B, |x, y| { *x += 1; *y += *x; });"),
        ("closure_hof_rebind", "fn hof_@ID(p: &mut i64, q: &mut i64, mut f: impl FnMut(&mut i64, &mut i64)) { f(p, q); f(q, p); }", "", "hof_@ID(@A, @B, |x, y| { let z = x; *z += *y; bump(y); });"),
        ("closure_shadow", "", "let mut f = |a: &mut i64, b: &mut i64| { *a += 2; let a = 9; *b += a; };", "f(@A, @B);"),
        ("method_arg", "", "let mut m = mk_s(1);", "ex += m.feed(@A) + m.feed(@B);"),
        ("aliases", "", "", "let ra = @A;\nlet rb = @B;\nex += two(ra, rb);\n*ra += 1;\n*rb += 2;"),
        ("aliases_crossed", "", "", "let ra = @A;\nlet rb = @B;\n*rb = *ra + 1;\n*ra = two(rb, ra);"),
        ("branch", "", "", "if ex > 50 { bump(@A) } else { bump(@B) }\nex += 40;"),
        ("nested_call", "", "", "let mut z = two(@A, @B);\nex += two(@B, &mut z);\nex += z;"),
    ];
    for (pn, decl, a, b, show) in pairs {
        for (cn, items, setup, call) in calls {
            for (ln, l) in PLACES {
                let call = call
                    .replace("@A", &format!("&mut {a}"))
                    .replace("@B", &format!("&mut {b}"));
                let stmt = if setup.is_empty() {
                    call
                } else {
                    format!("{setup}\n{call}")
                };
                out.push(case(Prog {
                    desc: format!("args pair={pn} op={cn} ctx={ln}"),
                    items: (*items).into(),
                    body: format!(
                        "let mut ex = 0i64;\n{decl}\n{}\nformat!(\"{{:?}}\", ({show}, ex))",
                        within(l, &stmt)
                    ),
                }));
            }
        }
    }
    // Two structs, and a struct with a part of another.
    let decl = "let mut a = mk_s(1);\nlet mut w = mk_w();\nlet mut v = vec![mk_s(5), mk_s(6)];\nlet mut os = Some(mk_s(7));";
    let recv = ["a", "w.s", "w.ss[0]", "v[1]", "os.as_mut().unwrap()"];
    let ops: &[(&str, &str)] = &[
        ("absorb", "@R.absorb(&mut @O);"),
        ("feed_field", "ex += @R.feed(&mut @O.n);"),
        ("feed_elem", "ex += @R.feed(&mut @O.xs[0]);"),
        ("ufcs", "S::absorb(&mut @R, &mut @O);"),
        ("swap", "std::mem::swap(&mut @R, &mut @O);"),
        ("swap_fields", "std::mem::swap(&mut @R.xs, &mut @O.xs);"),
        ("touch_value", "S::touch(&mut @R, @O.n);"),
        (
            "alias_absorb",
            "let r = &mut @R;\nlet o = &mut @O;\nr.absorb(o);\no.n += 1;\nr.n += 1;",
        ),
        ("grow_other", "ex += @R.grow(@O.grow(1));"),
        (
            "replace",
            "let old = std::mem::replace(&mut @R, @O.clone());\nex += old.n;",
        ),
    ];
    for r in recv {
        for o in recv {
            if r == o {
                continue;
            }
            for (on, op) in ops {
                for (ln, l) in &PLACES[..3] {
                    let fix = |t: &str| {
                        // `&mut os.as_mut().unwrap()` is a `&mut &mut S`.
                        t.replace("&mut os.as_mut().unwrap(),", "os.as_mut().unwrap(),")
                            .replace("&mut os.as_mut().unwrap())", "os.as_mut().unwrap())")
                            .replace("&mut os.as_mut().unwrap();", "os.as_mut().unwrap();")
                    };
                    let stmt = fix(&op.replace("@R", r).replace("@O", o));
                    out.push(case(Prog {
                        desc: format!("args2 recv={r} other={o} op={on} ctx={ln}"),
                        items: String::new(),
                        body: format!(
                            "let mut ex = 0i64;\n{decl}\n{}\nformat!(\"{{:?}}\", (a, w, v, os, ex))",
                            within(l, &stmt)
                        ),
                    }));
                }
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------

fn order(out: &mut Vec<Case>) {
    // How a counter steps: @N is an i64 0, 1, 2, .. and @U the same as an index below 3.
    let steps: &[(&str, &str, &str, &str)] = &[
        (
            "closure",
            "let mut c = 0i64;\nlet mut next = || { c += 1; c - 1 };",
            "next()",
            "(next() % 3) as usize",
        ),
        (
            "move_closure",
            "let mut c = 0i64;\nlet mut next = move || { c += 1; c - 1 };",
            "next()",
            "(next() % 3) as usize",
        ),
        (
            "fn",
            "let mut c = 0i64;",
            "nx_@ID(&mut c)",
            "ix_@ID(&mut c)",
        ),
        (
            "block",
            "let mut c = 0i64;",
            "{ c += 1; c - 1 }",
            "{ c += 1; ((c - 1) % 3) as usize }",
        ),
        (
            "method",
            "let mut c = mk_s(0);",
            "(c.grow(1) - 1)",
            "((c.grow(1) - 1) % 3) as usize",
        ),
        (
            "pop",
            "let mut c = vec![5i64, 4, 3, 2, 1, 0, 5, 4, 3, 2, 1, 0];",
            "c.pop().unwrap()",
            "(c.pop().unwrap() % 3) as usize",
        ),
    ];
    let items = "fn nx_@ID(c: &mut i64) -> i64 { *c += 1; *c - 1 }\nfn ix_@ID(c: &mut i64) -> usize { *c += 1; ((*c - 1) % 3) as usize }\nfn set_@ID(p: &mut i64, k: i64) { *p = *p * 10 + k; }\nfn st2_@ID(k: i64, p: &mut i64, j: i64) { *p = k * 100 + j; }\nfn ap_@ID(v: &mut Vec<i64>, k: i64, j: i64) { v.push(k); v.push(j); }";
    let exprs: &[(&str, &str)] = &[
        ("arg_after_place", "set_@ID(&mut v[@U], @N);"),
        ("arg_around_place", "st2_@ID(@N, &mut v[@U], @N);"),
        ("assign", "v[@U] = @N;"),
        ("assign_nested", "vv[@U][@U] = @N;"),
        ("compound", "v[@U] += @N;"),
        ("compound_nested", "vv[@U][@U] += @N * 10;"),
        ("compound_struct", "ss[@U].n += @N;"),
        ("compound_str", "ns[@U] += &format!(\"{}\", @N);"),
        ("push", "vv[@U].push(@N);"),
        ("insert", "vv[@U].insert(@U, @N);"),
        ("push_struct", "ss[@U].xs.push(@N);"),
        ("method", "ex += ss[@U].grow(@N);"),
        ("method_nested", "let g = ss[@U].grow(@N) * 100 + ss[@U].grow(@N);\nex += g;"),
        ("helper_list", "ap_@ID(&mut vv[@U], @N, @N);"),
        ("replace", "ex += std::mem::replace(&mut v[@U], @N);"),
        ("swap_elems", "v.swap(@U, @U);"),
        ("tuple", "let t = (@N, @N, @N);\nex += t.0 * 100 + t.1 * 10 + t.2;"),
        ("struct_lit", "let s = S { xs: vec![@N, @N], n: @N, name: format!(\"{}\", @N), o: Some(@N) };\nss.push(s);"),
        ("struct_update", "let s = S { o: Some(@N), n: @N, ..mk_s(@N) };\nss.push(s);"),
        ("list_lit", "let l = vec![@N, @N * 2, @N * 3];\nvv.push(l);"),
        ("sub", "ex += @N - @N * @N;"),
        ("compare", "if @N < @N { ex += 1; } else { ex += 100; }"),
        ("short_circuit", "if @N > 0 && @N > 0 { ex += 1; }\nif @N > 0 || @N > 0 { ex += 10; }\nex += @N * 1000;"),
        ("index_index", "ex += v[@U] * 10 + v[v2[@U] as usize];\nex += @N * 1000;"),
        ("get_mut_unwrap", "*v.get_mut(@U).unwrap() += @N;"),
        ("get_mut_helper", "set_@ID(v.get_mut(@U).unwrap(), @N);"),
        ("if_let_get", "if let Some(q) = v.get_mut(@U) { *q += @N; }"),
        ("goi", "*os[@U].get_or_insert(@N) += @N;"),
        ("opt_insert", "*os[@U].insert(@N) += @N;"),
        ("opt_replace", "let old = os[@U].replace(@N);\nex += old.unwrap_or(9);"),
        ("range_place", "bump(&mut v[1..][@U % 2]);\nex += @N;"),
        ("range_bounds", "for q in &mut v[0..@U + 1] { *q += @N; }"),
        ("alias", "let r = &mut v[@U];\n*r += @N;"),
        ("alias_field", "let r = &mut ss[@U].n;\n*r = *r * 10 + @N;"),
        ("match_scrut", "match @N { 0 => { ex += @N; } 1 | 2 => { ex += @N * 10; } k => { ex += k * 100; } }"),
        ("format", "let t = format!(\"{}-{}-{}\", @N, @N, @N);\nns.push(t);"),
        ("format_width", "let t = format!(\"{0}{1}{0}\", @N, @N);\nns.push(t);"),
        ("rhs_changes_list", "v[0] += { v[1] += 5; @N };"),
        ("rhs_changes_target", "v[0] = { v[0] += 5; v[0] + @N };"),
        ("rhs_pushes", "ex += v.len() as i64 * { v.push(@N); 10 } + v.len() as i64;"),
        ("args_push_len", "let t = two_@ID(v.len() as i64, { v.push(@N); v.len() as i64 });\nex += t;"),
        ("while_cond", "while @N < 3 { ex += 10; }"),
        ("for_range", "for k in @N..@N + 3 { ex = ex * 3 + k; }"),
        ("return_tuple_pat", "let (a, b) = (@N, @N);\nex += a * 10 + b;\nlet (ref mut p, q) = (@N, @N);\n*p += q;\nex += *p * 1000;"),
        ("chain_iter", "let t: Vec<i64> = vec![@N, @N].into_iter().map(|e| e * 10).collect();\nvv.push(t);"),
        ("nested_calls", "set_@ID(&mut v[@U], { set_@ID(&mut v2[@U], @N); @N });"),
        ("compound_call_mut", "v[0] += { set_@ID(&mut v2[0], 1); v2[0] };"),
        ("local_rhs_changes", "ex += { ex += 5; @N };"),
        ("local_lhs_first", "ex = ex + { ex += 5; ex } + ex;"),
        ("shadow_rhs", "let ex2 = { let ex = @N + 7; ex * 2 };\nex += ex2;"),
    ];
    let items = format!("{items}\nfn two_@ID(a: i64, b: i64) -> i64 {{ a * 100 + b }}");
    let decl = "let mut v = vec![1i64, 2, 1];\nlet mut v2 = vec![2i64, 0, 1];\nlet mut vv = vec![vec![1i64, 2, 3], vec![4, 5, 6], vec![7, 8, 9]];\nlet mut ss = vec![mk_s(1), mk_s(2), mk_s(3)];\nlet mut ns = vec![String::from(\"a\"), String::from(\"b\"), String::from(\"c\")];\nlet mut os = vec![None, Some(2i64), None];";
    // Only what the expression names is declared and printed.
    let names = ["v", "v2", "vv", "ss", "ns", "os"];
    for (sn, sdecl, n, u) in steps {
        for (en, e) in exprs {
            for (ln, l) in PLACES {
                let used: Vec<&str> = names
                    .iter()
                    .copied()
                    .filter(|name| {
                        e.match_indices(name).any(|(at, _)| {
                            let before = e[..at].chars().next_back();
                            let after = e[at + name.len()..].chars().next();
                            !before.is_some_and(|c| c.is_alphanumeric() || c == '_' || c == '@')
                                && matches!(after, Some('[' | '.' | ' '))
                        })
                    })
                    .collect();
                let decls: Vec<&str> = decl
                    .lines()
                    .filter(|d| used.iter().any(|u| d.starts_with(&format!("let mut {u} "))))
                    .collect();
                // The step's own state lives outside the context.
                let stmt = e.replace("@N", n).replace("@U", u);
                let show = used.join(", ");
                let sep = if used.is_empty() { "" } else { ", " };
                // The helpers the statement calls.
                let needed: Vec<&str> = items
                    .lines()
                    .filter(|i| {
                        let name = i[3..].split('(').next().unwrap_or("");
                        stmt.contains(name)
                    })
                    .collect();
                out.push(case(Prog {
                    desc: format!("order step={sn} op={en} ctx={ln}"),
                    items: needed.join("\n"),
                    body: format!(
                        "let mut ex = 0i64;\n{}\n{sdecl}\n{}\nformat!(\"{{:?}}\", ({show}{sep}ex, c))",
                        decls.join("\n"),
                        within(l, &stmt)
                    ),
                }));
            }
        }
    }
}

// ---------------------------------------------------------------------------------------------

fn clos(out: &mut Vec<Case>) {
    // A closure `i64 -> i64` with a state: name, setup, expression, what to print after.
    let makers: &[(&str, &str, &str, &str)] = &[
        ("pure", "", "|k: i64| k * 2 + 1", "0"),
        (
            "move_state",
            "let mut n = 10i64;",
            "move |k: i64| { n += k; n }",
            "n",
        ),
        (
            "shared_state",
            "let mut n = 10i64;",
            "|k: i64| { n += k; n }",
            "n",
        ),
        (
            "move_list",
            "let mut l = vec![1i64];\nlet n = 1i64;",
            "move |k: i64| { l.push(k); l.len() as i64 * 100 + l[0] }",
            "n",
        ),
        (
            "shared_list",
            "let mut n = vec![1i64];",
            "|k: i64| { n.push(k); n.len() as i64 }",
            "n",
        ),
        (
            "mut_param",
            "let n = 3i64;",
            "move |mut k: i64| { k += n; k *= 2; k }",
            "n",
        ),
        (
            "alias",
            "let mut n = mk_s(1);\nlet r = &mut n.xs;",
            "move |k: i64| { r.push(k); r.len() as i64 }",
            "n",
        ),
        (
            "alias_int",
            "let mut n = 5i64;\nlet r = &mut n;",
            "move |k: i64| { *r += k; *r }",
            "n",
        ),
        (
            "captures_closure",
            "let mut n = 10i64;\nlet mut inner = |k: i64| { n += k; n };",
            "|k: i64| inner(k) + inner(1)",
            "n",
        ),
        (
            "captures_move_closure",
            "let mut m = 10i64;\nlet n = 0i64;\nlet mut inner = move |k: i64| { m += k; m };",
            "move |k: i64| inner(k) * 10 + inner(1)",
            "n, m",
        ),
        (
            "struct_state",
            "let mut n = mk_s(1);",
            "|k: i64| n.grow(k)",
            "n",
        ),
        (
            "move_struct_field",
            "let mut n = mk_s(1);",
            "move |k: i64| { n.n += k; n.n }",
            "0",
        ),
        ("returned", "let n = 5i64;", "mk_@ID(n)", "n"),
        ("returned_state", "let n = 5i64;", "ms_@ID(n)", "n"),
    ];
    let items = "fn mk_@ID(n: i64) -> impl Fn(i64) -> i64 { move |k: i64| k * 10 + n }\nfn ms_@ID(mut n: i64) -> impl FnMut(i64) -> i64 { move |k: i64| { n += k; n } }\nfn call_@ID(f: &mut impl FnMut(i64) -> i64, k: i64) -> i64 { f(k) * 2 }\nfn own_@ID(mut f: impl FnMut(i64) -> i64) -> i64 { let a = f(1); let b = f(2); a * 1000 + b }\nfn down_@ID(f: impl FnMut(i64) -> i64) -> i64 { own_@ID(f) + 1 }\nfn dyn_@ID(f: &mut dyn FnMut(i64) -> i64) -> i64 { f(3) + f(4) }\nstruct F_@ID<T: FnMut(i64) -> i64> { f: T, k: i64 }\nstruct B_@ID { f: Box<dyn FnMut(i64) -> i64>, k: i64 }";
    let uses: &[(&str, &str)] = &[
        ("direct", "let mut f = @F;\nex += f(1);\nex = ex * 100 + f(2);"),
        ("in_vec", "let mut fs = vec![@F];\nex += (fs[0])(1);\nex = ex * 100 + (fs[0])(2);"),
        ("in_vec_loop", "let mut fs = vec![@F];\nfor f in fs.iter_mut() { ex += f(1); ex = ex * 100 + f(2); }"),
        ("in_vec_into", "let fs = vec![@F];\nfor mut f in fs { ex += f(1); ex = ex * 100 + f(2); }"),
        ("in_vec_pushed", "let mut fs = Vec::new();\nfs.push(@F);\nex += (fs[0])(1);\nex = ex * 100 + (fs[0])(2);"),
        ("in_tuple", "let mut t = (@F, 7i64);\nex += (t.0)(1);\nex = ex * 100 + (t.0)(2) + t.1;"),
        ("tuple_destr", "let (mut f, k) = (@F, 7i64);\nex += f(1);\nex = ex * 100 + f(2) + k;"),

        ("by_mut_ref", "let mut f = @F;\nex += call_@ID(&mut f, 1);\nex = ex * 100 + call_@ID(&mut f, 2) + f(3);"),
        ("by_dyn_ref", "let mut f = @F;\nex += dyn_@ID(&mut f);\nex = ex * 100 + f(3);"),
        ("owned_arg", "ex += own_@ID(@F);"),
        ("owned_arg_var", "let f = @F;\nex += own_@ID(f);"),
        ("two_down", "ex += down_@ID(@F);"),
        ("by_mut_ref_down", "let mut f = @F;\nex += down_@ID(&mut f);\nex = ex * 100 + f(3);"),
        ("wrapped", "let mut f = @F;\nlet mut g = |k: i64| f(k) + f(k + 1);\nex += g(1);\nex = ex * 100 + g(2);"),
        ("wrapped_move", "let mut f = @F;\nlet mut g = move |k: i64| f(k) + f(k + 1);\nex += g(1);\nex = ex * 100 + g(2);"),
        ("moved_name", "let f = @F;\nlet mut g = f;\nex += g(1);\nex = ex * 100 + g(2);"),
        ("mapped", "let l: Vec<i64> = vec![1i64, 2, 3].into_iter().map(@F).collect();\nfor k in l { ex = ex * 100 + k; }"),
        ("mapped_var", "let mut f = @F;\nlet l: Vec<i64> = vec![1i64, 2, 3].into_iter().map(|k| f(k)).collect();\nfor k in l { ex = ex * 100 + k; }\nex += f(1);"),
        ("mapped_mut_ref", "let mut f = @F;\nlet l: Vec<i64> = vec![1i64, 2].into_iter().map(&mut f).collect();\nfor k in l { ex = ex * 100 + k; }\nex += f(1);"),
        ("in_loop", "for j in 0..2i64 { let mut f = @F; ex = ex * 100 + f(j) + f(j); }"),
        ("shadowed", "let mut f = @F;\nex += f(1);\n{ let f = |k: i64| k * 1000; ex += f(1); }\nex += f(2);"),
        ("returned_block", "let mut f = { let z = 1i64; let _ = z; @F };\nex += f(1);\nex = ex * 100 + f(2);"),
        ("conditional", "let mut f = @F;\nif ex == 0 { ex += f(1); }\nwhile ex < 1000 { ex += f(100); }"),
    ];
    for (mn, setup, f, show) in makers {
        for (un, u) in uses {
            let stmt = u.replace("@F", f);
            let all = format!("{setup}\n{stmt}");
            // Item groups the program names (`down` needs `own`).
            let needed: Vec<&str> = items
                .lines()
                .filter(|i| {
                    let name = i
                        .trim_start_matches("fn ")
                        .trim_start_matches("struct ")
                        .split(['(', '<', ' '])
                        .next()
                        .unwrap_or("");
                    all.contains(name) || (name == "own_@ID" && all.contains("down_@ID"))
                })
                .collect();
            for scoped in [false, true] {
                let run = if scoped {
                    format!("let mut outer = || {{\n{stmt}\n}};\nouter();")
                } else {
                    stmt.clone()
                };
                out.push(case(Prog {
                    desc: format!(
                        "clos make={mn} op={un} ctx={}",
                        if scoped { "closure" } else { "straight" }
                    ),
                    items: needed.join("\n"),
                    body: format!(
                        "let mut ex = 0i64;\n{setup}\n{run}\nformat!(\"{{:?}}\", (ex, {show}))"
                    ),
                }));
            }
        }
    }
    // Several closures over the same or their own state.
    let many: &[(&str, &str, &str)] = &[
        ("own_state_each", "", "let mut fs = Vec::new();\nfor j in 0..3i64 { let mut n = j * 10; fs.push(move |k: i64| { n += k; n }); }\nfor f in fs.iter_mut() { ex = ex * 100 + f(1); }\nfor f in fs.iter_mut() { ex = ex * 100 + f(1); }"),
        ("factory_twice", "fn ctr_@ID(mut n: i64) -> impl FnMut() -> i64 { move || { n += 1; n } }", "let mut a = ctr_@ID(0);\nlet mut b = ctr_@ID(10);\na();\nb();\nex = a() * 100 + b();"),
        ("factory_list", "fn ctr_@ID(mut n: i64) -> impl FnMut() -> i64 { move || { n += 1; n } }", "let mut fs = vec![ctr_@ID(0), ctr_@ID(10)];\n(fs[0])();\n(fs[1])();\n(fs[1])();\nfor f in fs.iter_mut() { ex = ex * 100 + f(); }"),
        ("factory_param", "fn wrap_@ID(mut f: impl FnMut(i64) -> i64) -> impl FnMut(i64) -> i64 { let mut n = 0; move |k| { n += 1; f(k) + n } }", "let mut n = 5i64;\nlet mut g = wrap_@ID(|k: i64| { n += k; n });\nex = g(1) * 100 + g(2);\nex += n;"),
        ("factory_nested", "fn add_@ID(n: i64) -> impl Fn(i64) -> i64 { move |k| k + n }\nfn twice_@ID(f: impl Fn(i64) -> i64) -> impl Fn(i64) -> i64 { move |k| f(f(k)) }", "let g = twice_@ID(twice_@ID(add_@ID(3)));\nex = g(1) * 100 + g(2);"),

        ("mut_args", "", "let fs = vec![|v: &mut i64| *v += 1, |v: &mut i64| *v *= 5];\nlet mut a = 2i64;\nfor f in fs.iter() { f(&mut a); }\n(fs[0])(&mut a);\nlet mut l = vec![1i64, 2];\n(fs[1])(&mut l[1]);\nex = a * 100 + l[0] * 10 + l[1];"),

        ("mut_args_returned", "fn mk2_@ID(n: i64) -> impl Fn(&mut i64) { move |v: &mut i64| *v += n }", "let f = mk2_@ID(4);\nlet mut a = 3i64;\nf(&mut a);\nlet r = &mut a;\nf(r);\nmk2_@ID(100)(r);\nex = a;"),
        ("two_share", "", "let mut n = 1i64;\n{ let mut up = || n += 10; up(); up(); }\nlet mut down = || { n -= 3; n };\nex = down() * 100;\nex += down();\nex += n * 10000;"),
        ("closure_in_closure_state", "", "let mut n = 1i64;\nlet mut outer = || { let mut m = 0i64; let mut inner = || { m += 1; n += m; }; inner(); inner(); m * 10 };\nex = outer() + outer();\nex = ex * 1000 + n;"),
        ("move_nested_state", "", "let mut n = 1i64;\nlet mut outer = move || { let mut inner = || { n += 1; n }; inner() * 10 + inner() };\nex = outer() * 1000 + outer();\nex = ex * 10 + n;"),
        ("move_in_nonmove", "", "let mut n = 1i64;\nlet mut outer = || { let mut inner = move || { n += 1; n }; inner(); inner() };\nex = outer() * 100 + outer();\nex = ex * 10 + n;"),
        ("nonmove_in_move", "", "let mut n = 1i64;\nlet mut l = vec![0i64];\nlet r = &mut l;\nlet mut outer = move || { let mut inner = || { n += 1; r.push(n); }; inner(); inner(); r.len() as i64 };\nex = outer() * 100 + outer();\nex = ex * 100 + n * 10 + l.len() as i64;"),
        ("recursion_via_fn", "fn rec_@ID(k: i64, f: &mut impl FnMut(i64)) { if k > 0 { f(k); rec_@ID(k - 1, f); } }", "let mut n = 1i64;\nrec_@ID(3, &mut |k| n = n * 10 + k);\nex = n;"),
        ("rec_dyn", "fn rec_@ID(k: i64, f: &mut dyn FnMut(i64)) { if k > 0 { f(k); rec_@ID(k - 1, f); } }", "let mut n = 1i64;\nrec_@ID(3, &mut |k| n = n * 10 + k);\nex = n;"),

        ("take_closure", "", "let mut n = 5i64;\nlet mut o = Some(|k: i64| { n += k; n });\nif let Some(mut f) = o.take() { ex = f(1) * 100 + f(2); }\nex = ex * 10 + if o.is_none() { 1 } else { 0 };\nex += n * 100000;"),
        ("captured_then_changed", "", "let mut n = 5i64;\nlet f = move |k: i64| k + n;\nn += 100;\nex = f(1) * 1000 + n;"),
        ("captured_field_then_changed", "", "let mut s = mk_s(1);\nlet k = s.n;\nlet f = move |j: i64| j + k;\ns.n += 100;\nex = f(1) * 1000 + s.n;"),
        ("fn_once_string", "fn once_@ID(f: impl FnOnce() -> String) -> i64 { f().len() as i64 }", "let mut t = String::from(\"abc\");\nlet u = t.clone();\nex = once_@ID(move || { let mut u = u; u.push('d'); u });\nt.push('e');\nex = ex * 10 + t.len() as i64;"),
    ];
    for (n, items, stmt) in many {
        for (ln, l) in PLACES {
            out.push(case(Prog {
                desc: format!("clos many={n} ctx={ln}"),
                items: (*items).into(),
                body: format!(
                    "let mut ex = 0i64;\n{}\nformat!(\"{{:?}}\", ex)",
                    within(l, stmt)
                ),
            }));
        }
    }
}

// ---------------------------------------------------------------------------------------------

fn ints(out: &mut Vec<Case>) {
    let mut push = |desc: String, items: &str, body: String| {
        out.push(case(Prog {
            desc,
            items: items.into(),
            body,
        }))
    };
    // Arithmetic at the edges of each width.
    type Edge = (&'static str, &'static str, &'static str);
    let edges: &[(&str, &[Edge])] = &[
        (
            "i8",
            &[
                ("i8::MAX", "+", "1"),
                ("i8::MIN", "-", "1"),
                ("100", "*", "2"),
                ("i8::MIN", "/", "-1"),
                ("i8::MIN", "%", "-1"),
                ("1", "<<", "7"),
                ("1", "<<", "8"),
                ("-128", ">>", "3"),
            ],
        ),
        (
            "i16",
            &[
                ("i16::MAX", "+", "1"),
                ("300", "*", "300"),
                ("1", "<<", "15"),
                ("1", "<<", "16"),
            ],
        ),
        (
            "i32",
            &[
                ("i32::MAX", "+", "1"),
                ("i32::MIN", "-", "1"),
                ("65536", "*", "65536"),
                ("i32::MIN", "/", "-1"),
                ("1", "<<", "31"),
                ("1", "<<", "32"),
                ("-1", ">>", "31"),
                ("i32::MAX", "+", "0"),
            ],
        ),
        (
            "i64",
            &[
                ("i64::MAX", "+", "1"),
                ("i64::MIN", "-", "1"),
                ("i64::MAX", "*", "2"),
                ("i64::MIN", "/", "-1"),
                ("i64::MIN", "%", "-1"),
                ("1", "<<", "62"),
                ("1", "<<", "63"),
                ("1", "<<", "64"),
                ("-7", "/", "2"),
                ("-7", "%", "2"),
                ("7", "/", "-2"),
                ("7", "%", "-2"),
                ("-7", ">>", "1"),
                ("7", "/", "0"),
                ("7", "%", "0"),
                ("-6", "&", "3"),
                ("-6", "|", "3"),
                ("-6", "^", "3"),
            ],
        ),
        (
            "u8",
            &[
                ("255", "+", "1"),
                ("0", "-", "1"),
                ("5", "-", "6"),
                ("16", "*", "16"),
                ("1", "<<", "7"),
                ("1", "<<", "8"),
                ("255", "<<", "1"),
                ("200", "/", "7"),
                ("200", ">>", "3"),
            ],
        ),
        (
            "u16",
            &[
                ("u16::MAX", "+", "1"),
                ("3", "-", "4"),
                ("256", "*", "256"),
                ("u16::MAX", "<<", "4"),
            ],
        ),
        (
            "u32",
            &[
                ("u32::MAX", "+", "1"),
                ("3", "-", "4"),
                ("65536", "*", "65536"),
                ("1", "<<", "31"),
                ("u32::MAX", "<<", "1"),
            ],
        ),
        (
            "u64",
            &[
                ("u64::MAX", "+", "1"),
                ("3", "-", "4"),
                ("u64::MAX", "-", "1"),
                ("u64::MAX", "/", "2"),
                ("1", "<<", "63"),
                ("i64::MAX as u64", "+", "1"),
                ("u64::MAX", ">>", "1"),
                ("u64::MAX", "&", "255"),
                ("u64::MAX", "^", "1"),
            ],
        ),
        (
            "usize",
            &[
                ("0", "-", "1"),
                ("2", "-", "3"),
                ("usize::MAX", "+", "1"),
                ("7", "/", "2"),
                ("7", "%", "4"),
                ("10", "-", "10"),
            ],
        ),
        (
            "isize",
            &[("-3", "+", "1"), ("isize::MAX", "+", "1"), ("-7", "%", "4")],
        ),
    ];
    for (ty, cases) in edges {
        for (a, op, b) in *cases {
            let shift = *op == "<<" || *op == ">>";
            let bt = if shift { "u32" } else { ty };
            for (form, body) in [
                ("let", format!("let a: {ty} = {a};\nlet b: {bt} = {b};\nlet c = a {op} b;\nformat!(\"{{c:?}}\")")),
                ("alias", format!("let mut v: Vec<{ty}> = vec![{a}, 1];\nlet b: {bt} = {b};\nlet r = &mut v[0];\n*r {op}= b;\nformat!(\"{{v:?}}\")")),
            ] {
                push(format!("ints type={ty} a={} op={op} b={b} form={form}", a.replace(' ', "_")), "", body);
            }
        }
    }
    // Casts: a value of each type at its edges, cast to every width.
    let vals: &[(&str, &[&str])] = &[
        (
            "i64",
            &["-1", "300", "-129", "i64::MIN", "4294967296", "3000000000"],
        ),
        ("i32", &["-1", "70000", "i32::MIN"]),
        ("i8", &["-1", "-128"]),
        ("u8", &["200", "255"]),
        ("u32", &["u32::MAX", "3000000000"]),
        ("u64", &["u64::MAX", "9223372036854775808"]),
        ("usize", &["usize::MAX", "7"]),
        ("f64", &["-1.9", "300.7", "1e20", "f64::NAN", "-0.5"]),
        ("bool", &["true"]),
        ("char", &["'z'"]),
    ];
    for (from, list) in vals {
        for v in *list {
            // One case per source value, all targets in one tuple.
            push(
                format!("ints cast from={from} value={v}"),
                "",
                format!("let a: {from} = {v};\nformat!(\"{{:?}}\", (a as i8, a as i16, a as i32, a as i64, a as u8, a as u16, a as u32, a as u64, a as usize))"),
            );
            push(
                format!("ints cast_float from={from} value={v}"),
                "",
                format!("let a: {from} = {v};\nformat!(\"{{:?}}\", (a as f64, a as f32))"),
            );
            push(
                format!("ints cast_back from={from} value={v}"),
                "",
                format!("let a: {from} = {v};\nlet mut n = 0i64;\nn += a as u8 as i64;\nn = n * 3 + a as i8 as i64;\nn = n * 3 + a as i32 as u8 as i64;\nn = n * 3 + (a as u32 >> 4) as i64;\nformat!(\"{{n}}\")"),
            );
        }
    }
    // Methods.
    let methods: &[(&str, &str)] = &[
        ("wrapping_add", "a.wrapping_add(b)"),
        ("wrapping_sub", "a.wrapping_sub(b)"),
        ("wrapping_mul", "a.wrapping_mul(b)"),
        ("checked_add", "a.checked_add(b)"),
        ("checked_sub", "a.checked_sub(b)"),
        ("checked_mul", "a.checked_mul(b)"),
        ("checked_div", "a.checked_div(b)"),
        ("checked_rem", "a.checked_rem(b)"),
        ("saturating_add", "a.saturating_add(b)"),
        ("saturating_sub", "a.saturating_sub(b)"),
        ("min", "a.min(b)"),
        ("max", "a.max(b)"),
        ("cmp", "a.cmp(&b)"),
        ("not", "!a"),
    ];
    let signed: &[(&str, &str)] = &[("abs", "a.abs()"), ("neg", "-a")];
    let mvals: &[(&str, &[(&str, &str)])] = &[
        (
            "i64",
            &[
                ("-7", "3"),
                ("i64::MAX", "2"),
                ("i64::MIN", "1"),
                ("5", "0"),
            ],
        ),
        ("i32", &[("-7", "3"), ("i32::MAX", "2"), ("i32::MIN", "1")]),
        ("i8", &[("-7", "3"), ("127", "2"), ("-128", "1")]),
        ("u8", &[("250", "10"), ("3", "10"), ("0", "1")]),
        ("u32", &[("u32::MAX", "2"), ("3", "10")]),
        ("u64", &[("u64::MAX", "2"), ("3", "10")]),
        ("usize", &[("3", "10"), ("0", "1"), ("12", "5")]),
    ];
    for (ty, list) in mvals {
        for (a, b) in *list {
            let extra: &[(&str, &str)] = if ty.starts_with('i') { signed } else { &[] };
            for (mn, m) in methods.iter().chain(extra) {
                push(
                    format!("ints method={mn} type={ty} a={a} b={b}"),
                    "",
                    format!("let a: {ty} = {a};\nlet b: {ty} = {b};\nlet _ = b;\nformat!(\"{{:?}}\", {m})"),
                );
            }
        }
    }
    // Index arithmetic, literals and inference.
    let misc: &[(&str, &str)] = &[
        ("index_back", "let v = vec![1i64, 2, 3];\nlet mut i = v.len() - 1;\nlet mut n = 0;\nwhile i > 0 { n = n * 10 + v[i]; i -= 1; }\nformat!(\"{:?}\", (n, i))"),
        ("index_under", "let v = vec![1i64, 2, 3];\nlet i = 0usize;\nlet j = i - 1;\nformat!(\"{:?}\", v.get(j))"),
        ("index_under_wrapped", "let v = vec![1i64, 2, 3];\nlet i = 0usize;\nlet j = (i + v.len() - 1) % v.len();\nformat!(\"{:?}\", v[j])"),
        ("index_neg_cast", "let v = vec![1i64, 2, 3];\nlet k = -1i64;\nformat!(\"{:?}\", v.get(k as usize))"),
        ("index_neg_panics", "let v = vec![1i64, 2, 3];\nlet k = -1i64;\nformat!(\"{:?}\", v[k as usize])"),
        ("len_minus", "let v: Vec<i64> = vec![];\nlet n = v.len() - 1;\nformat!(\"{n}\")"),
        ("len_minus_cast", "let v: Vec<i64> = vec![];\nlet n = v.len() as i64 - 1;\nformat!(\"{n}\")"),
        ("len_diff", "let v = vec![1i64, 2];\nlet u = vec![1i64, 2, 3];\nlet n = v.len() - u.len();\nformat!(\"{n}\")"),
        ("len_saturating", "let v = vec![1i64, 2];\nlet u = vec![1i64, 2, 3];\nlet n = v.len().saturating_sub(u.len());\nformat!(\"{n}\")"),
        ("default_i32", "let a = 2147483647;\nlet b = a + 1;\nformat!(\"{b}\")"),
        ("default_i32_mul", "let a = 100000;\nlet b = a * a;\nformat!(\"{b}\")"),
        ("sum_u8", "let v = vec![200u8, 100];\nlet n: u8 = v.iter().sum();\nformat!(\"{n}\")"),
        ("sum_u8_wide", "let v = vec![200u8, 100];\nlet n: i64 = v.iter().map(|e| *e as i64).sum();\nformat!(\"{n}\")"),
        ("struct_u8", "let mut p = (250u8, 1i64);\np.0 += 10;\nformat!(\"{:?}\", p)"),
        ("struct_u8_wrapping", "let mut p = (250u8, 1i64);\np.0 = p.0.wrapping_add(10);\nformat!(\"{:?}\", p)"),
        ("loop_u8", "let mut n = 0u8;\nfor _ in 0..300 { n = n.wrapping_add(1); }\nformat!(\"{n}\")"),
        ("loop_u8_panics", "let mut n = 0u8;\nfor _ in 0..300 { n += 1; }\nformat!(\"{n}\")"),
        ("char_math", "let c = (b'a' + 2) as char;\nformat!(\"{c}{}\", ('a' as u8 + 1) as char)"),

        ("not_u8", "let a = 5u8;\nformat!(\"{}\", !a)"),
        ("mask", "let a = 0xABCDi64;\nformat!(\"{:?}\", ((a >> 8) & 0xFF, a & 0xFF, (a << 4) & 0xFFFF))"),
        ("float_to_int", "let f = 2.99f64;\nformat!(\"{:?}\", (f as i64, (f * 100.0) as i64, f.round() as i64, (-f) as u8, f.floor() as usize))"),
        ("int_div_float", "let a = 7i64;\nformat!(\"{:?}\", (a / 2, a as f64 / 2.0, (a as f64 / 2.0) as i64))"),


        ("range_rev_usize", "let mut n = 0usize;\nfor i in (0..4usize).rev() { n = n * 10 + i; }\nformat!(\"{n}\")"),
        ("range_empty_neg", "let a = 3i64;\nlet mut n = 0;\nfor i in 0..a - 5 { n += i + 1; }\nformat!(\"{n}\")"),
        ("range_usize_under", "let v: Vec<i64> = vec![];\nlet mut n = 0;\nfor i in 0..v.len() - 1 { n += i; }\nformat!(\"{n}\")"),
        ("neg_literal_method", "format!(\"{:?}\", (-5i64).abs())"),
        ("neg_literal_precedence", "format!(\"{:?}\", (-5i64.abs(), -2i64.pow(2)))"),
        ("fn_ret_u8", "let f = |a: u8, b: u8| -> u8 { a + b };\nformat!(\"{}\", f(200, 100))"),

        ("parse", "format!(\"{:?}\", (\"300\".parse::<u8>().is_ok(), \"-5\".parse::<i64>().unwrap_or(0), \"-5\".parse::<usize>().is_ok()))"),
        ("i64_from", "let a = 200u8;\nformat!(\"{}\", i64::from(a) * 100)"),
        ("into", "let a = 200u8;\nlet b: i64 = a.into();\nformat!(\"{}\", b * 100)"),
        ("mean_u8", "let (a, b) = (200u8, 100u8);\nformat!(\"{}\", (a as u16 + b as u16) / 2)"),
        ("color_pack", "let (r, g, b) = (255u8, 128u8, 1u8);\nlet c = (r as u32) << 24 | (g as u32) << 16 | (b as u32) << 8 | 0xFF;\nformat!(\"{:?}\", (c, (c >> 24) as u8, (c >> 16) as u8, c as u8))"),
        ("u32_shift_drop", "let c = 0xFF000000u32;\nformat!(\"{:?}\", (c << 4, (c << 4) >> 28))"),
        ("i32_shift_sign", "let c = 0x7F000000i32;\nformat!(\"{:?}\", (c << 4, (c << 4) >> 28))"),
    ];
    for (n, b) in misc {
        push(format!("ints misc={n}"), "", (*b).into());
    }
}

// ---------------------------------------------------------------------------------------------

/// Small cases for causes the other parts found: guest `&mut self` methods named like a builtin,
/// ways to write the receiver, copies of closures with a state, and aliases never used.
fn small(out: &mut Vec<Case>) {
    let mut push =
        |desc: String, items: String, body: String| out.push(case(Prog { desc, items, body }));
    let names = [
        "update", "notify", "read", "emit", "get", "take", "find", "count", "then", "filter",
        "map", "skip", "first", "last", "join", "trim", "contains", "repeat", "position",
        "collect", "push", "insert", "remove", "replace", "clear", "swap", "sort", "len",
        "is_empty", "next", "set", "add", "abs", "split",
    ];
    for name in names {
        for (ln, l) in PLACES {
            for (rn, call) in [
                ("direct", format!("ex += z.{name}(3);")),
                ("alias", format!("let r = &mut z;\nex += r.{name}(3);")),
                ("elem", format!("ex += v[1].{name}(3);")),
            ] {
                push(
                    format!("small name={name} op={rn} ctx={ln}"),
                    format!("#[derive(Debug, Clone)]\nstruct Z_@ID {{ n: i64 }}\nimpl Z_@ID {{ fn {name}(&mut self, k: i64) -> i64 {{ self.n += k; self.n }} }}"),
                    format!("let mut ex = 0i64;\nlet mut z = Z_@ID {{ n: 1 }};\nlet mut v = vec![z.clone(), z.clone()];\n{}\nformat!(\"{{:?}}\", (z.n, v.iter().map(|e| e.n).sum::<i64>(), ex))", within(l, call.as_str())),
                );
            }
        }
    }
    for (sn, sig) in [
        ("short", "&mut self"),
        ("typed_self", "self: &mut Self"),
        ("typed_name", "self: &mut Z_@ID"),
    ] {
        for (ln, l) in PLACES {
            push(
                format!("small receiver={sn} ctx={ln}"),
                format!(
                    "struct Z_@ID {{ n: i64 }}\nimpl Z_@ID {{ fn go({sig}) {{ self.n += 1; }} }}"
                ),
                format!(
                    "let mut z = Z_@ID {{ n: 1 }};\n{}\nformat!(\"{{}}\", z.n)",
                    within(l, "z.go();")
                ),
            );
        }
    }
    let bodies = [
        ("closure_copied", "let mut n = 0i64;\nlet mut a = move || { n += 1; n };\na();\nlet mut b = a;\nlet y = b();\nlet z = a();\nformat!(\"{y} {z}\")"),
        ("closure_copied_vec", "let mut n = 0i64;\nlet a = move || { n += 1; n };\nlet mut v = vec![a, a];\n(v[0])();\n(v[0])();\nformat!(\"{}\", (v[1])())"),
        ("closure_copied_arg", "let mut n = 0i64;\nlet a = move || { n += 1; n };\nformat!(\"{} {}\", run_@ID(a), run_@ID(a))"),
        ("closure_copied_capture", "let mut n = 0i64;\nlet mut a = move || { n += 1; n };\nlet mut b = move || a();\nb();\nformat!(\"{} {}\", b(), a())"),
        ("alias_elem", "let mut v: Vec<i64> = vec![];\nlet r = &mut v[0];\nformat!(\"{}\", v.len())"),
        ("alias_elem_used", "let mut v: Vec<i64> = vec![];\nlet r = &mut v[0];\n*r += 1;\nformat!(\"{}\", v.len())"),
        ("alias_elem_field", "let mut v: Vec<S> = vec![];\nlet r = &mut v[0].n;\nformat!(\"{}\", v.len())"),
        ("alias_elem_shared", "let v: Vec<i64> = vec![];\nlet r = &v[0];\nformat!(\"{}\", v.len())"),
        ("alias_payload", "let mut o: Option<S> = None;\nlet r = &mut o.as_mut().unwrap().n;\nformat!(\"{o:?}\")"),
        ("alias_get", "let mut v: Vec<i64> = vec![];\nlet r = v.get_mut(3).unwrap();\nformat!(\"{v:?}\")"),
    ];
    for (n, b) in bodies {
        let items = if b.contains("run_@ID") {
            "fn run_@ID(mut f: impl FnMut() -> i64) -> i64 { f() }"
        } else {
            ""
        };
        push(format!("small misc={n}"), items.into(), b.into());
    }
    for (n, items, b) in super::hand::HAND {
        push(format!("small hand={n}"), (*items).into(), (*b).into());
    }
}

/// Every family's cases, sampled to about `cap` per family.
pub fn all(cap: usize) -> Vec<Case> {
    let mut rng = Rng::new(77);
    let mut out = Vec::new();
    let families: [fn(&mut Vec<Case>); 5] = [args, order, clos, ints, small];
    for f in families {
        let mut part = Vec::new();
        f(&mut part);
        while part.len() > cap {
            let k = rng.below(part.len());
            part.swap_remove(k);
        }
        out.extend(part);
    }
    out
}
