//! `#[hot_ui]` attribute macro expansion.

use proc_macro::TokenStream;

#[cfg(not(feature = "dev"))]
pub fn expand(_attr: TokenStream, item: TokenStream) -> TokenStream {
    // Zero-cost non-dev mode: emit the original function completely untouched.
    item
}

#[cfg(feature = "dev")]
pub fn expand(_attr: TokenStream, item: TokenStream) -> TokenStream {
    use proc_macro2::Span;
    use quote::{format_ident, quote};
    use syn::{parse_macro_input, FnArg, Ident, ItemFn, Pat};

    let func = parse_macro_input!(item as ItemFn);

    let attrs = &func.attrs;
    let vis = &func.vis;
    let sig = &func.sig;
    let fn_ident = &sig.ident;
    let fn_name_str = fn_ident.to_string();
    let cold_ident = format_ident!("__hot_cold_{}", fn_ident);

    let mut cold_sig = sig.clone();
    cold_sig.ident = cold_ident.clone();
    let body = &func.block;

    // Normalize wrapper parameter names (replace `_` with `__hot_pN`) so we can forward them.
    let mut wrapper_sig = sig.clone();
    let mut forward_args = Vec::new();
    let mut hot_arg_exprs = Vec::new();
    let mut window_ident: Option<Ident> = None;
    let mut cx_ident: Option<Ident> = None;

    for (idx, input) in wrapper_sig.inputs.iter_mut().enumerate() {
        match input {
            FnArg::Receiver(r) => {
                return syn::Error::new_spanned(
                    r,
                    "#[hot_ui] can only be applied to free functions (not methods taking `self`)",
                )
                .to_compile_error()
                .into();
            }
            FnArg::Typed(pat_type) => {
                let param_ident = match &*pat_type.pat {
                    Pat::Ident(pi) => pi.ident.clone(),
                    _ => {
                        let synth = format_ident!("__hot_p{idx}", span = Span::call_site());
                        *pat_type.pat = Pat::Ident(syn::PatIdent {
                            attrs: Vec::new(),
                            by_ref: None,
                            mutability: None,
                            ident: synth.clone(),
                            subpat: None,
                        });
                        synth
                    }
                };
                forward_args.push(quote!(#param_ident));

                let (ty_name, ref_kind) = inspect_type(&pat_type.ty);
                let is_ref_mut = matches!(ref_kind, RefKind::Mut);

                if ty_name.ends_with("Slots") {
                    hot_arg_exprs.push(quote!(hot_ui::HotArg::Slots(#param_ident)));
                } else if ty_name.ends_with("Callback") {
                    hot_arg_exprs.push(quote!(hot_ui::HotArg::Callback(
                        hot_ui::callback::erase_callback_any(&#param_ident)
                    )));
                } else if is_ref_mut && ty_name.ends_with("Window") {
                    window_ident = Some(param_ident);
                    hot_arg_exprs.push(quote!(hot_ui::HotArg::Window));
                } else if is_ref_mut
                    && (ty_name == "App" || ty_name.ends_with("Context") || ty_name.ends_with("Cx"))
                {
                    cx_ident = Some(param_ident);
                    hot_arg_exprs.push(quote!(hot_ui::HotArg::Cx));
                } else {
                    // Value param: pass inner `&T` directly when already borrowed so `T: Any + Clone`
                    // satisfies `ViaOpaque` even for non-`'static` references like `&Theme`.
                    let wrap_expr = match ref_kind {
                        RefKind::Owned => quote!(hot_ui::value::spec::HotWrap(&#param_ident)),
                        RefKind::Shared => quote!(hot_ui::value::spec::HotWrap(#param_ident)),
                        RefKind::Mut => quote!(hot_ui::value::spec::HotWrap(&*#param_ident)),
                    };
                    hot_arg_exprs.push(quote!(hot_ui::HotArg::Value((&&&#wrap_expr).__hot_to())));
                }
            }
        }
    }

    let dispatch_call = match (window_ident, cx_ident) {
        (Some(w), Some(c)) => quote! {
            hot_ui::dispatch::try_eval_with_window_cached(&__HOT_META, __hot_entry, __hot_args, #w, #c)
        },
        (None, Some(c)) => quote! {
            hot_ui::dispatch::try_eval_cx_only_cached(&__HOT_META, __hot_entry, __hot_args, #c)
        },
        (None, None) => quote! {
            hot_ui::dispatch::try_eval_pure_cached(&__HOT_META, __hot_entry, __hot_args)
        },
        (Some(_), None) => {
            return syn::Error::new_spanned(
                sig,
                "#[hot_ui] function taking `&mut Window` must also take `&mut App` (or `&mut Cx`)",
            )
            .to_compile_error()
            .into();
        }
    };

    // Strip any `mut` on pattern bindings inside the wrapper signature (the cold fn keeps its own).
    for input in wrapper_sig.inputs.iter_mut() {
        if let FnArg::Typed(pat_type) = input {
            if let Pat::Ident(pi) = &mut *pat_type.pat {
                pi.mutability = None;
            }
        }
    }

    let expanded = quote! {
        #[cold]
        #[doc(hidden)]
        #[allow(dead_code, unused_variables, unused_mut, missing_docs, clippy::all)]
        #cold_sig #body

        #(#attrs)*
        #vis #wrapper_sig {
            static __HOT_META: hot_ui::HotFnMeta = hot_ui::HotFnMeta {
                name: #fn_name_str,
                manifest_dir: env!("CARGO_MANIFEST_DIR"),
                file_macro: file!(),
                module_path: module_path!(),
            };
            static __HOT_REGISTERED: ::std::sync::Once = ::std::sync::Once::new();
            __HOT_REGISTERED.call_once(|| {
                let _ = hot_ui::HotRegistry::global().resolve_meta(&__HOT_META);
            });
            ::std::thread_local! {
                static __HOT_CACHE: hot_ui::dispatch::HotFnCache = const {
                    hot_ui::dispatch::HotFnCache::new()
                };
            }

            if let ::std::option::Option::Some(__hot_entry) =
                __HOT_CACHE.with(|__c| __c.lookup(&__HOT_META))
            {
                #[allow(unused_imports)]
                use hot_ui::value::spec::{ViaAsRefStr as _, ViaHotValue as _, ViaOpaque as _};
                let __hot_args = vec![ #(#hot_arg_exprs),* ];
                if let ::std::option::Option::Some(__hot_el) = #dispatch_call {
                    return __hot_el;
                }
            }

            #cold_ident(#(#forward_args),*)
        }
    };
    expanded.into()
}

#[cfg(feature = "dev")]
#[derive(Clone, Copy)]
enum RefKind {
    Owned,
    Shared,
    Mut,
}

#[cfg(feature = "dev")]
fn inspect_type(ty: &syn::Type) -> (String, RefKind) {
    match ty {
        syn::Type::Reference(r) => {
            let (name, _) = inspect_type(&r.elem);
            let kind = if r.mutability.is_some() {
                RefKind::Mut
            } else {
                RefKind::Shared
            };
            (name, kind)
        }
        syn::Type::Path(p) => (
            p.path
                .segments
                .last()
                .map(|s| s.ident.to_string())
                .unwrap_or_default(),
            RefKind::Owned,
        ),
        syn::Type::Paren(p) => inspect_type(&p.elem),
        syn::Type::Group(g) => inspect_type(&g.elem),
        _ => (String::new(), RefKind::Owned),
    }
}
