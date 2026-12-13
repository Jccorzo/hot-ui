//! The sandbox check: code that would reach outside the interpreter, with the span of each use.

use syn::spanned::Spanned;
use syn::visit::Visit;

use super::CompileDiag;

/// Every use in `file` that a sandboxed engine refuses: `unsafe` blocks, functions, traits and
/// impls; `extern` blocks, crates and ABIs; raw pointer types and `&raw`; `env!`,
/// `option_env!`, `include!`, `include_str!` and `include_bytes!`; and paths into `std::fs`,
/// `std::process`, `std::net` and `std::env` (also through `core` or a leading `::`).
pub fn sandbox_violations(module: &str, file: &syn::File) -> Vec<CompileDiag> {
    let mut v = Sandbox {
        module,
        out: Vec::new(),
    };
    v.visit_file(file);
    v.out
}

/// [`sandbox_violations`] for items parsed one by one, each with the lines before it.
pub(crate) fn sandbox_item_violations<'a>(
    module: &str,
    items: impl IntoIterator<Item = (u32, &'a syn::Item)>,
) -> Vec<CompileDiag> {
    let mut v = Sandbox {
        module,
        out: Vec::new(),
    };
    for (shift, item) in items {
        crate::lower::with_line_shift(shift, || v.visit_item(item));
    }
    v.out
}

struct Sandbox<'a> {
    module: &'a str,
    out: Vec<CompileDiag>,
}

impl Sandbox<'_> {
    fn deny(&mut self, span: proc_macro2::Span, what: &str) {
        let span = crate::lower::span_of(span);
        let mut d = CompileDiag::at(
            self.module,
            span,
            format!("{what} is not allowed in a sandboxed module"),
        );
        d.hint = Some("the sandbox runs pure view code; move this into the host and expose it as a host function".into());
        self.out.push(d);
    }

    fn check_path(&mut self, path: &syn::Path) {
        let segs: Vec<String> = path.segments.iter().map(|s| s.ident.to_string()).collect();
        let start = segs.iter().position(|s| s == "std" || s == "core");
        if let Some(i) = start {
            if let Some(next) = segs.get(i + 1) {
                if matches!(next.as_str(), "fs" | "process" | "net" | "env") {
                    let shown = segs[i..(i + 2)].join("::");
                    self.deny(path.span(), &format!("`{shown}`"));
                }
            }
        }
    }
}

impl<'ast> Visit<'ast> for Sandbox<'_> {
    fn visit_expr_unsafe(&mut self, e: &'ast syn::ExprUnsafe) {
        self.deny(e.unsafe_token.span, "`unsafe`");
        syn::visit::visit_expr_unsafe(self, e);
    }

    fn visit_signature(&mut self, s: &'ast syn::Signature) {
        if let Some(u) = &s.unsafety {
            self.deny(u.span, "`unsafe fn`");
        }
        if let Some(abi) = &s.abi {
            self.deny(abi.extern_token.span, "`extern`");
        }
        syn::visit::visit_signature(self, s);
    }

    fn visit_item_impl(&mut self, i: &'ast syn::ItemImpl) {
        if let Some(u) = &i.unsafety {
            self.deny(u.span, "`unsafe impl`");
        }
        syn::visit::visit_item_impl(self, i);
    }

    fn visit_item_trait(&mut self, i: &'ast syn::ItemTrait) {
        if let Some(u) = &i.unsafety {
            self.deny(u.span, "`unsafe trait`");
        }
        syn::visit::visit_item_trait(self, i);
    }

    fn visit_item_foreign_mod(&mut self, i: &'ast syn::ItemForeignMod) {
        self.deny(i.abi.extern_token.span, "an `extern` block");
    }

    fn visit_item_extern_crate(&mut self, i: &'ast syn::ItemExternCrate) {
        self.deny(i.extern_token.span, "`extern crate`");
    }

    fn visit_type_ptr(&mut self, t: &'ast syn::TypePtr) {
        self.deny(t.star_token.span, "a raw pointer");
        syn::visit::visit_type_ptr(self, t);
    }

    fn visit_expr_raw_addr(&mut self, e: &'ast syn::ExprRawAddr) {
        self.deny(e.and_token.span, "a raw pointer (`&raw`)");
        syn::visit::visit_expr_raw_addr(self, e);
    }

    fn visit_macro(&mut self, m: &'ast syn::Macro) {
        if let Some(last) = m.path.segments.last() {
            let name = last.ident.to_string();
            if matches!(
                name.as_str(),
                "env" | "option_env" | "include" | "include_str" | "include_bytes"
            ) {
                self.deny(m.path.span(), &format!("`{name}!`"));
            }
        }
        self.check_path(&m.path);
    }

    fn visit_path(&mut self, p: &'ast syn::Path) {
        self.check_path(p);
        syn::visit::visit_path(self, p);
    }

    fn visit_use_tree(&mut self, t: &'ast syn::UseTree) {
        let mut segs = Vec::new();
        let mut cur = t;
        loop {
            match cur {
                syn::UseTree::Path(p) => {
                    segs.push(p.ident.clone());
                    cur = &p.tree;
                }
                syn::UseTree::Name(n) => {
                    segs.push(n.ident.clone());
                    break;
                }
                syn::UseTree::Rename(r) => {
                    segs.push(r.ident.clone());
                    break;
                }
                syn::UseTree::Group(g) => {
                    for item in &g.items {
                        let mut sub = Sandbox {
                            module: self.module,
                            out: Vec::new(),
                        };
                        let prefix: syn::Path = syn::Path {
                            leading_colon: None,
                            segments: segs.iter().cloned().map(syn::PathSegment::from).collect(),
                        };
                        if !segs.is_empty() {
                            sub.check_use(&prefix, item);
                        }
                        self.out.extend(sub.out);
                    }
                    return;
                }
                syn::UseTree::Glob(_) => break,
            }
        }
        if !segs.is_empty() {
            let path = syn::Path {
                leading_colon: None,
                segments: segs.into_iter().map(syn::PathSegment::from).collect(),
            };
            self.check_path(&path);
        }
    }
}

impl Sandbox<'_> {
    fn check_use(&mut self, prefix: &syn::Path, item: &syn::UseTree) {
        let mut path = prefix.clone();
        if let syn::UseTree::Path(p) = item {
            path.segments.push(syn::PathSegment::from(p.ident.clone()));
        } else if let syn::UseTree::Name(n) = item {
            path.segments.push(syn::PathSegment::from(n.ident.clone()));
        }
        self.check_path(&path);
    }
}
