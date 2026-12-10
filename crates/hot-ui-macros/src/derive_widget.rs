//! `#[derive(HotWidget)]` implementation for custom fluent-builder widgets.

use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, Data, DeriveInput, Fields, Type};

use crate::derive_value::field_from_hot_expr;

pub fn expand(input: TokenStream) -> TokenStream {
    let input = parse_macro_input!(input as DeriveInput);
    let name = &input.ident;
    let name_str = name.to_string();
    let (impl_generics, ty_generics, where_clause) = input.generics.split_for_impl();

    let use_default = input.attrs.iter().any(|a| {
        if !a.path().is_ident("hot_widget") {
            return false;
        }
        a.parse_args::<syn::Ident>()
            .map(|id| id == "default")
            .unwrap_or(false)
    });

    let Data::Struct(st) = &input.data else {
        return syn::Error::new_spanned(&input, "#[derive(HotWidget)] only supports named structs")
            .to_compile_error()
            .into();
    };
    let Fields::Named(named) = &st.fields else {
        return syn::Error::new_spanned(
            &input,
            "#[derive(HotWidget)] requires named struct fields",
        )
        .to_compile_error()
        .into();
    };

    let method_names: Vec<String> = named
        .named
        .iter()
        .map(|f| f.ident.as_ref().unwrap().to_string())
        .collect();

    let field_inits: Vec<_> = named
        .named
        .iter()
        .enumerate()
        .map(|(idx, f)| {
            let fi = f.ident.as_ref().unwrap();
            let fstr = fi.to_string();
            let ty = &f.ty;
            let conv = field_from_hot_expr(quote!(__arg), ty);
            if use_default {
                quote! {
                    #fi: match __args.get(#idx) {
                        ::std::option::Option::Some(__arg) => #conv.ok_or_else(|| {
                            format!("{}::new arg #{} (`{}`) has incompatible type", #name_str, #idx, #fstr)
                        })?,
                        ::std::option::Option::None => ::std::default::Default::default(),
                    }
                }
            } else {
                quote! {
                    #fi: {
                        let __arg = __args.get(#idx).ok_or_else(|| {
                            format!("{}::new missing argument #{} (`{}`)", #name_str, #idx, #fstr)
                        })?;
                        #conv.ok_or_else(|| {
                            format!("{}::new arg #{} (`{}`) has incompatible type", #name_str, #idx, #fstr)
                        })?
                    }
                }
            }
        })
        .collect();

    let setter_arms: Vec<_> = named
        .named
        .iter()
        .map(|f| {
            let fi = f.ident.as_ref().unwrap();
            let fstr = fi.to_string();
            let ty = &f.ty;
            let conv = field_from_hot_expr(quote!(__arg), ty);
            let is_bool = matches!(ty, Type::Path(tp) if tp.path.is_ident("bool"));
            if is_bool {
                quote! {
                    #fstr => {
                        if __args.is_empty() {
                            self.#fi = true;
                            ::std::result::Result::Ok(true)
                        } else {
                            let __arg = &__args[0];
                            self.#fi = #conv.ok_or_else(|| {
                                format!("{}.{}() expects bool", #name_str, #fstr)
                            })?;
                            ::std::result::Result::Ok(true)
                        }
                    }
                }
            } else {
                quote! {
                    #fstr => {
                        let __arg = __args.first().ok_or_else(|| {
                            format!("{}.{}() expects 1 argument", #name_str, #fstr)
                        })?;
                        self.#fi = #conv.ok_or_else(|| {
                            format!("{}.{}() has incompatible argument type", #name_str, #fstr)
                        })?;
                        ::std::result::Result::Ok(true)
                    }
                }
            }
        })
        .collect();

    quote! {
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        impl #impl_generics hot_ui::HotWidget for #name #ty_generics #where_clause {
            fn widget_name() -> &'static str {
                #name_str
            }

            fn widget_methods() -> &'static [&'static str] {
                &[ #(#method_names),* ]
            }

            fn from_hot_args(__args: &[hot_ui::HotVal]) -> ::std::result::Result<Self, ::std::string::String> {
                #[allow(unused_imports)]
                use hot_ui::value::spec::{FromViaHotValue as _, FromViaOpaque as _, FromViaStr as _};
                ::std::result::Result::Ok(Self {
                    #(#field_inits),*
                })
            }

            fn apply_hot_method(
                &mut self,
                __method: &str,
                __args: &[hot_ui::HotVal],
            ) -> ::std::result::Result<bool, ::std::string::String> {
                #[allow(unused_imports)]
                use hot_ui::value::spec::{FromViaHotValue as _, FromViaOpaque as _, FromViaStr as _};
                match __method {
                    #(#setter_arms,)*
                    _ => ::std::result::Result::Ok(false),
                }
            }
        }
    }
    .into()
}
