//! `bind_gpui!($gpui)` and `bind_gpui_kit!($gpui)` code generation.
//!
//! Generates a consumer-local GPUI [`hot_ui::UiBackend`] inside the host crate so `hot-ui`
//! itself stays 100% free of GPUI dependencies. Zero `unsafe`, `#[allow(missing_docs)]` on all
//! emitted items.

use proc_macro::TokenStream;
use quote::quote;
use syn::{parse_macro_input, Path};

mod core;
mod kit;

pub fn expand_bind_gpui(input: TokenStream) -> TokenStream {
    let gpui = parse_macro_input!(input as Path);
    let parts = [
        core::local_convert(&gpui),
        core::node_types(&gpui),
        core::backend_struct(),
        core::watcher(&gpui),
        core::converters(&gpui),
        core::styled_dispatch(&gpui),
        core::element_dispatch(&gpui),
        core::backend_impl(&gpui),
    ];
    quote! { #(#parts)* }.into()
}

pub fn expand_bind_gpui_kit(input: TokenStream) -> TokenStream {
    let gpui = parse_macro_input!(input as Path);
    let parts = [
        kit::theme_and_helpers(&gpui),
        kit::node_enum(&gpui),
        kit::tooltip_helper(&gpui),
        kit::custom_node_impl(&gpui),
        kit::install(&gpui),
    ];
    quote! { #(#parts)* }.into()
}
