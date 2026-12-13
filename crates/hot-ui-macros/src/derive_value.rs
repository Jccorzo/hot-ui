//! `#[derive(HotValue)]` implementation with autoref specialization and recursive `Option<T>` /
//! `Vec<T>` handling.

use proc_macro::TokenStream;
use proc_macro2::TokenStream as TokenStream2;
use quote::{format_ident, quote};
use syn::{parse_macro_input, Data, DeriveInput, Fields, GenericArgument, PathArguments, Type};

pub fn expand(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;
    let name_str = name.to_string();
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();
    let has_lifetimes = input.generics.lifetimes().next().is_some();

    let (to_hot_body, from_hot_opt) = match &input.data {
        Data::Struct(st) => {
            let to_body = struct_to_hot(&name_str, &st.fields);
            let from_body = if !has_lifetimes && !fields_have_refs(&st.fields) {
                Some(struct_from_hot(name, &name_str, &st.fields))
            } else {
                None
            };
            (to_body, from_body)
        }
        Data::Enum(en) => {
            let to_body = enum_to_hot(&name_str, en);
            let from_body =
                if !has_lifetimes && !en.variants.iter().any(|v| fields_have_refs(&v.fields)) {
                    Some(enum_from_hot(name, en))
                } else {
                    None
                };
            (to_body, from_body)
        }
        Data::Union(u) => {
            return syn::Error::new_spanned(u.union_token, "HotValue cannot be derived for unions")
                .to_compile_error()
                .into();
        }
    };

    let from_hot_fn = from_hot_opt.map(|body| {
        quote! {
            fn from_hot(__v: &hot_ui::HotVal) -> ::std::option::Option<Self> {
                #[allow(unused_imports)]
                use hot_ui::value::spec::{FromViaHotValue as _, FromViaOpaque as _, FromViaStr as _};
                #body
            }
        }
    });

    quote! {
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl #impl_generics hot_ui::HotValue for #name #ty_generics #where_clause {
            fn to_hot(&self) -> hot_ui::HotVal {
                #[allow(unused_imports)]
                use hot_ui::value::spec::{ViaAsRefStr as _, ViaHotValue as _, ViaOpaque as _};
                #to_hot_body
            }
            #from_hot_fn
        }
    }
    .into()
}

/// Converts a field expression `&T` into a `HotVal`, unwrapping `Option<Inner>` and `Vec<Inner>`
/// so types like `Option<SharedString>` or `Vec<SharedString>` remain proper `Opt`/`List` values
/// instead of falling back to `Opaque`.
pub(crate) fn field_to_hot_expr(expr: TokenStream2, ty: &Type) -> TokenStream2 {
    if let Some(inner) = unwrap_single_generic(ty, "Option") {
        let inner_conv = field_to_hot_expr(quote!(__inner), inner);
        return quote! {
            match #expr {
                ::std::option::Option::Some(__inner) => hot_ui::HotVal::some(#inner_conv),
                ::std::option::Option::None => hot_ui::HotVal::none(),
            }
        };
    }
    if let Some(inner) = unwrap_single_generic(ty, "Vec") {
        let inner_conv = field_to_hot_expr(quote!(__item), inner);
        return quote! {
            hot_ui::HotVal::list(
                (#expr).iter().map(|__item| #inner_conv).collect()
            )
        };
    }
    quote! {
        (&&&hot_ui::value::spec::HotWrap(#expr)).__hot_to()
    }
}

/// Converts a `&HotVal` back into a Rust value of type `ty`, supporting `Option<Inner>`,
/// `Vec<Inner>`, `HotValue`, `From<String>`, and `OpaqueVal`.
pub(crate) fn field_from_hot_expr(val_expr: TokenStream2, ty: &Type) -> TokenStream2 {
    if let Some(inner) = unwrap_single_generic(ty, "Option") {
        let inner_conv = field_from_hot_expr(quote!(__inner.as_ref()), inner);
        return quote! {
            match #val_expr {
                hot_ui::HotVal::Opt(::std::option::Option::None) => ::std::option::Option::Some(::std::option::Option::None),
                hot_ui::HotVal::Opt(::std::option::Option::Some(__inner)) => (#inner_conv).map(::std::option::Option::Some),
                _ => ::std::option::Option::None,
            }
        };
    }
    if let Some(inner) = unwrap_single_generic(ty, "Vec") {
        let inner_conv = field_from_hot_expr(quote!(__item), inner);
        return quote! {
            match #val_expr {
                hot_ui::HotVal::List(__items) => __items
                    .iter()
                    .map(|__item| #inner_conv)
                    .collect::<::std::option::Option<::std::vec::Vec<_>>>(),
                _ => ::std::option::Option::None,
            }
        };
    }
    quote! {
        (&&&hot_ui::value::spec::HotTy::<#ty>::new()).__hot_from(#val_expr)
    }
}

pub(crate) fn unwrap_single_generic<'a>(ty: &'a Type, wrapper: &str) -> Option<&'a Type> {
    let Type::Path(tp) = ty else {
        return None;
    };
    let seg = tp.path.segments.last()?;
    if seg.ident != wrapper {
        return None;
    }
    let PathArguments::AngleBracketed(ab) = &seg.arguments else {
        return None;
    };
    if ab.args.len() != 1 {
        return None;
    }
    match ab.args.first()? {
        GenericArgument::Type(inner) => Some(inner),
        _ => None,
    }
}

fn fields_have_refs(fields: &Fields) -> bool {
    fields.iter().any(|f| type_contains_ref(&f.ty))
}

fn type_contains_ref(ty: &Type) -> bool {
    match ty {
        Type::Reference(_) => true,
        Type::Path(tp) => tp.path.segments.iter().any(|s| match &s.arguments {
            PathArguments::AngleBracketed(ab) => ab.args.iter().any(|a| match a {
                GenericArgument::Type(t) => type_contains_ref(t),
                GenericArgument::Lifetime(_) => true,
                _ => false,
            }),
            _ => false,
        }),
        Type::Tuple(t) => t.elems.iter().any(type_contains_ref),
        Type::Slice(_) => true,
        _ => false,
    }
}

fn struct_to_hot(name_str: &str, fields: &Fields) -> TokenStream2 {
    let (keys, convs): (Vec<String>, Vec<TokenStream2>) = match fields {
        Fields::Named(named) => named
            .named
            .iter()
            .map(|f| {
                let ident = f.ident.as_ref().unwrap();
                (
                    ident.to_string(),
                    field_to_hot_expr(quote!(&self.#ident), &f.ty),
                )
            })
            .unzip(),
        Fields::Unnamed(unnamed) => unnamed
            .unnamed
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let idx = syn::Index::from(i);
                (i.to_string(), field_to_hot_expr(quote!(&self.#idx), &f.ty))
            })
            .unzip(),
        Fields::Unit => {
            return quote! {
                hot_ui::HotVal::new_struct(
                    #name_str,
                    ::std::vec::Vec::new(),
                )
            };
        }
    };
    // One shape per type (and thread), made on first use: field reads in interpreted code go
    // straight to their slot, and the field names are shared instead of allocated per value.
    quote! {
        {
            ::std::thread_local! {
                static __HOT_SHAPE: ::std::rc::Rc<hot_ui::StructShape> =
                    hot_ui::StructShape::compiled(#name_str, &[ #(#keys),* ]);
            }
            let __fields = ::std::vec![ #(#convs),* ];
            __HOT_SHAPE.with(|__shape| {
                hot_ui::HotVal::Struct(::std::rc::Rc::new(
                    hot_ui::StructVal::with_compiled_shape(__shape, __fields),
                ))
            })
        }
    }
}

fn struct_from_hot(ident: &syn::Ident, _name_str: &str, fields: &Fields) -> TokenStream2 {
    match fields {
        Fields::Named(named) => {
            let inits = named.named.iter().map(|f| {
                let fi = f.ident.as_ref().unwrap();
                let key = fi.to_string();
                let conv = field_from_hot_expr(quote!(__fv), &f.ty);
                quote! {
                    #fi: {
                        let __fv = __v.field(#key)?;
                        #conv?
                    }
                }
            });
            quote! {
                match __v {
                    hot_ui::HotVal::Struct(_) => ::std::option::Option::Some(#ident { #(#inits),* }),
                    _ => ::std::option::Option::None,
                }
            }
        }
        Fields::Unnamed(unnamed) => {
            let inits = unnamed.unnamed.iter().enumerate().map(|(i, f)| {
                let key = i.to_string();
                let conv = field_from_hot_expr(quote!(__fv), &f.ty);
                quote! {
                    {
                        let __fv = __v.field(#key)?;
                        #conv?
                    }
                }
            });
            quote! {
                match __v {
                    hot_ui::HotVal::Struct(_) => ::std::option::Option::Some(#ident( #(#inits),* )),
                    _ => ::std::option::Option::None,
                }
            }
        }
        Fields::Unit => quote! {
            match __v {
                hot_ui::HotVal::Struct(_) => ::std::option::Option::Some(#ident),
                _ => ::std::option::Option::None,
            }
        },
    }
}

fn enum_to_hot(ty_str: &str, en: &syn::DataEnum) -> TokenStream2 {
    let arms = en.variants.iter().map(|v| {
        let vi = &v.ident;
        let vstr = vi.to_string();
        match &v.fields {
            Fields::Unit => quote! {
                Self::#vi => hot_ui::HotVal::Enum {
                    ty: ::std::rc::Rc::from(#ty_str),
                    variant: ::std::rc::Rc::from(#vstr),
                    fields: hot_ui::EnumFields::Unit,
                }
            },
            Fields::Unnamed(u) => {
                let bindings: Vec<_> = (0..u.unnamed.len())
                    .map(|i| format_ident!("__f{i}"))
                    .collect();
                let convs = u
                    .unnamed
                    .iter()
                    .zip(&bindings)
                    .map(|(f, b)| field_to_hot_expr(quote!(#b), &f.ty));
                quote! {
                    Self::#vi( #(#bindings),* ) => hot_ui::HotVal::Enum {
                        ty: ::std::rc::Rc::from(#ty_str),
                        variant: ::std::rc::Rc::from(#vstr),
                        fields: hot_ui::EnumFields::Tuple(vec![ #(#convs),* ]),
                    }
                }
            }
            Fields::Named(n) => {
                let idents: Vec<_> = n.named.iter().map(|f| f.ident.as_ref().unwrap()).collect();
                let convs = n.named.iter().map(|f| {
                    let fi = f.ident.as_ref().unwrap();
                    let key = fi.to_string();
                    let conv = field_to_hot_expr(quote!(#fi), &f.ty);
                    quote! { (::std::rc::Rc::from(#key), #conv) }
                });
                quote! {
                    Self::#vi { #(#idents),* } => hot_ui::HotVal::Enum {
                        ty: ::std::rc::Rc::from(#ty_str),
                        variant: ::std::rc::Rc::from(#vstr),
                        fields: hot_ui::EnumFields::Named(vec![ #(#convs),* ]),
                    }
                }
            }
        }
    });
    quote! { match self { #(#arms),* } }
}

fn enum_from_hot(ident: &syn::Ident, en: &syn::DataEnum) -> TokenStream2 {
    let arms = en.variants.iter().map(|v| {
        let vi = &v.ident;
        let vstr = vi.to_string();
        match &v.fields {
            Fields::Unit => quote! {
                (#vstr, hot_ui::EnumFields::Unit) => ::std::option::Option::Some(#ident::#vi)
            },
            Fields::Unnamed(u) => {
                let exprs = u.unnamed.iter().enumerate().map(|(i, f)| {
                    let conv = field_from_hot_expr(quote!(__items.get(#i)?), &f.ty);
                    quote! { #conv? }
                });
                let expected = u.unnamed.len();
                quote! {
                    (#vstr, hot_ui::EnumFields::Tuple(__items)) if __items.len() == #expected => {
                        ::std::option::Option::Some(#ident::#vi( #(#exprs),* ))
                    }
                }
            }
            Fields::Named(n) => {
                let exprs = n.named.iter().map(|f| {
                    let fi = f.ident.as_ref().unwrap();
                    let key = fi.to_string();
                    let conv = field_from_hot_expr(quote!(__fv), &f.ty);
                    quote! {
                        #fi: {
                            let __fv = __named.iter().find(|(k, _)| &**k == #key).map(|(_, v)| v)?;
                            #conv?
                        }
                    }
                });
                quote! {
                    (#vstr, hot_ui::EnumFields::Named(__named)) => {
                        ::std::option::Option::Some(#ident::#vi { #(#exprs),* })
                    }
                }
            }
        }
    });
    quote! {
        match __v {
            hot_ui::HotVal::Enum { variant, fields, .. } => match (&**variant, fields) {
                #(#arms,)*
                _ => ::std::option::Option::None,
            },
            _ => ::std::option::Option::None,
        }
    }
}
