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
    // The return type the wrapper converts a run's value into, when it can name it; `None`
    // keeps the element-only dispatch (an `impl Trait`, or a type with a lifetime in it).
    let ret_ty: Option<proc_macro2::TokenStream> = match &sig.output {
        syn::ReturnType::Default => Some(quote!(())),
        syn::ReturnType::Type(_, ty) => nameable_return(ty).then(|| quote!(#ty)),
    };
    let named_ret = ret_ty.is_some();
    // Whether the window parameter is a `&mut Ui` (which may come without a context).
    let mut window_is_ui = false;
    // The copy-outs of `&mut T` value parameters: their declarations, and their write-backs.
    let mut out_decls = Vec::new();
    let mut out_writes = Vec::new();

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
                    if named_ret {
                        hot_arg_exprs.push(quote!(hot_ui::HotArg::AnySlots(#param_ident)));
                    } else {
                        hot_arg_exprs.push(quote!(hot_ui::HotArg::Slots(#param_ident)));
                    }
                } else if ty_name.ends_with("Callback") {
                    hot_arg_exprs.push(quote!(hot_ui::HotArg::Callback(
                        hot_ui::callback::erase_callback_any(&#param_ident)
                    )));
                } else if is_ref_mut && (ty_name.ends_with("Window") || ty_name == "Ui") {
                    window_is_ui = ty_name == "Ui";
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
                    let now = quote!((&&&#wrap_expr).__hot_to());
                    match mut_target(&pat_type.ty) {
                        // `&mut T` of a type the wrapper can name: copied in, and the run's final
                        // value copied back out when the type converts back.
                        Some(target) => {
                            let out = format_ident!("__hot_out_{}", idx);
                            let name = param_ident.to_string();
                            out_decls.push(quote! {
                                let mut #out =
                                    (&&&&hot_ui::dispatch::out_spec::HotOutTy::<#target>::new())
                                        .__hot_out(#name);
                            });
                            out_writes.push(quote! {
                                (&&hot_ui::dispatch::out_spec::HotOutTy::<#target>::new())
                                    .__hot_write(&mut #out, &mut *#param_ident);
                            });
                            hot_arg_exprs.push(quote!(#out.arg(#now)));
                        }
                        None => hot_arg_exprs.push(quote!(hot_ui::HotArg::Value(#now))),
                    }
                }
            }
        }
    }

    if window_ident.is_some() && cx_ident.is_none() && !(named_ret && window_is_ui) {
        let message = if window_is_ui {
            "#[hot_ui] function returning `impl Trait` (or a type with a lifetime) and taking \
             `&mut Ui` must also take a context parameter"
        } else {
            "#[hot_ui] function taking `&mut Window` must also take `&mut App` (or `&mut Cx`); \
             only a `&mut Ui` may come without a context"
        };
        return syn::Error::new_spanned(sig, message)
            .to_compile_error()
            .into();
    }

    let dispatch_call = if let Some(ret_ty) = &ret_ty {
        let window_arg = match &window_ident {
            Some(w) => quote!(::std::option::Option::Some(&mut *#w)),
            None => quote!(::std::option::Option::None::<&mut hot_ui::dispatch::Absent>),
        };
        let cx_arg = match &cx_ident {
            Some(c) => quote!(::std::option::Option::Some(&mut *#c)),
            None => quote!(::std::option::Option::None::<&mut hot_ui::dispatch::Absent>),
        };
        quote! {
            hot_ui::dispatch::try_eval_ret(
                &__HOT_META,
                __hot_entry,
                __hot_args,
                #window_arg,
                #cx_arg,
                (&&&&hot_ui::dispatch::HotRetTy::<#ret_ty>::new()).__hot_ret(),
            )
        }
    } else {
        match (window_ident, cx_ident) {
            (Some(w), Some(c)) => quote! {
                hot_ui::dispatch::try_eval_with_window_cached(&__HOT_META, __hot_entry, __hot_args, #w, #c)
            },
            (None, Some(c)) => quote! {
                hot_ui::dispatch::try_eval_cx_only_cached(&__HOT_META, __hot_entry, __hot_args, #c)
            },
            (None, None) => quote! {
                hot_ui::dispatch::try_eval_pure_cached(&__HOT_META, __hot_entry, __hot_args)
            },
            (Some(_), None) => unreachable!("refused above"),
        }
    };
    let args_ty = if named_ret {
        quote!(: ::std::vec::Vec<hot_ui::HotArg<'_, hot_ui::dispatch::NoElement>>)
    } else {
        quote!()
    };
    let ret_imports = quote! {
        #[allow(unused_imports)]
        use hot_ui::dispatch::ret_spec::{
            RetViaHotValue as _, RetViaNothing as _, RetViaOpaque as _,
            RetViaOptionOpaque as _,
        };
        #[allow(unused_imports)]
        use hot_ui::dispatch::out_spec::{
            OutViaHotValue as _, OutViaNothing as _, OutViaOpaque as _,
            OutViaOptionOpaque as _, OutWrite as _, OutWriteNothing as _,
        };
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
                #ret_imports
                #(#out_decls)*
                let __hot_args #args_ty = vec![ #(#hot_arg_exprs),* ];
                if let ::std::option::Option::Some(__hot_el) = #dispatch_call {
                    #(#out_writes)*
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

/// Whether the wrapper can name `ty` as the type a run's value converts to: a type without
/// `impl Trait`, references or lifetimes (those keep the element-only dispatch, which infers
/// the type from the compiled function).
#[cfg(feature = "dev")]
fn nameable_return(ty: &syn::Type) -> bool {
    use proc_macro2::{TokenStream, TokenTree};
    use quote::ToTokens;
    fn plain(tokens: TokenStream) -> bool {
        tokens.into_iter().all(|t| match t {
            TokenTree::Ident(i) => i != "impl",
            TokenTree::Punct(p) => p.as_char() != '&' && p.as_char() != '\'',
            TokenTree::Group(g) => plain(g.stream()),
            TokenTree::Literal(_) => true,
        })
    }
    !matches!(ty, syn::Type::Never(_)) && plain(ty.to_token_stream())
}

/// The `T` of a `&mut T` parameter, when the wrapper can name it (see [`nameable_return`]):
/// the type its final value is copied back as.
#[cfg(feature = "dev")]
fn mut_target(ty: &syn::Type) -> Option<&syn::Type> {
    match ty {
        syn::Type::Reference(r) if r.mutability.is_some() => {
            (nameable_return(&r.elem) && !unsized_syntax(&r.elem)).then_some(&*r.elem)
        }
        syn::Type::Paren(p) => mut_target(&p.elem),
        syn::Type::Group(g) => mut_target(&g.elem),
        _ => None,
    }
}

/// Whether `ty` is written as an unsized type (`[T]`, `str`, `dyn Trait`): copied in only.
/// Other unsized types (an alias of one, a `?Sized` generic) are found by the copy-out's
/// autoref specialization, which writes back only to `Sized` types.
#[cfg(feature = "dev")]
fn unsized_syntax(ty: &syn::Type) -> bool {
    match ty {
        syn::Type::Slice(_) | syn::Type::TraitObject(_) => true,
        syn::Type::Path(p) => p.qself.is_none() && p.path.is_ident("str"),
        syn::Type::Paren(p) => unsized_syntax(&p.elem),
        syn::Type::Group(g) => unsized_syntax(&g.elem),
        _ => false,
    }
}
