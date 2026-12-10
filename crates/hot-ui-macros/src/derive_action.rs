//! `#[derive(HotAction)]` implementation for typed action enums emitted via `HotCallback`.

use proc_macro::TokenStream;
use quote::{format_ident, quote};
use syn::{parse_macro_input, Data, DeriveInput, Fields};

use crate::derive_value::{field_from_hot_expr, field_to_hot_expr};

pub fn expand(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;
    let ty_str = name.to_string();
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let Data::Enum(en) = &input.data else {
        return syn::Error::new_spanned(&input, "#[derive(HotAction)] only supports enums")
            .to_compile_error()
            .into();
    };

    let from_arms = en.variants.iter().map(|v| {
        let vi = &v.ident;
        let vstr = vi.to_string();
        match &v.fields {
            Fields::Unit => quote! {
                (#vstr, hot_ui::EnumFields::Unit) => ::std::option::Option::Some(Self::#vi)
            },
            Fields::Unnamed(u) => {
                let exprs = u.unnamed.iter().enumerate().map(|(i, f)| {
                    let conv = field_from_hot_expr(quote!(__items.get(#i)?), &f.ty);
                    quote! { #conv? }
                });
                let expected = u.unnamed.len();
                quote! {
                    (#vstr, hot_ui::EnumFields::Tuple(__items)) if __items.len() == #expected => {
                        ::std::option::Option::Some(Self::#vi( #(#exprs),* ))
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
                        ::std::option::Option::Some(Self::#vi { #(#exprs),* })
                    }
                }
            }
        }
    });

    let to_arms = en.variants.iter().map(|v| {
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

    quote! {
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl #impl_generics hot_ui::HotAction for #name #ty_generics #where_clause {
            fn from_hot_action(__v: &hot_ui::HotVal) -> ::std::option::Option<Self> {
                #[allow(unused_imports)]
                use hot_ui::value::spec::{FromViaHotValue as _, FromViaOpaque as _, FromViaStr as _};
                match __v {
                    hot_ui::HotVal::Enum { variant, fields, .. } => match (&**variant, fields) {
                        #(#from_arms,)*
                        _ => ::std::option::Option::None,
                    },
                    _ => ::std::option::Option::None,
                }
            }

            fn to_hot_action(&self) -> hot_ui::HotVal {
                #[allow(unused_imports)]
                use hot_ui::value::spec::{ViaAsRefStr as _, ViaHotValue as _, ViaOpaque as _};
                match self {
                    #(#to_arms),*
                }
            }
        }
    }
    .into()
}
