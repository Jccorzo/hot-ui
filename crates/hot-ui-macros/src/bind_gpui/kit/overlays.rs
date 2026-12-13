//! Overlays: `Popover`, the context-menu builders (`PopupMenu`, `PopupMenuItem`), `Dialog`,
//! `AlertDialog`, `DialogFooter`, `Notification` and the window helpers that open them
//! (`window.open_dialog`, `window.push_notification`, ...).

use proc_macro2::TokenStream as TokenStream2;
use quote::quote;
use syn::Path;

use super::{
    arm, click_arm, ctor_fn, host_fn, ident, payload_arm, widget, Arg, Family, KitPart, Payload,
    Widget,
};

/// `"method" => el.method(move |_event, window, cx| -> bool ..),`: the closure's `bool` says
/// whether the dialog closes. A closure that fails (a diagnostic) or returns something else
/// keeps it open.
fn confirm_arm(label: &str, method: &str) -> TokenStream2 {
    let what = format!("{label}::{method}");
    let m = ident(method);
    quote! {
        #method => {
            let cl = hot_arg_closure(args, #what)?;
            let backend = ctx.backend.clone();
            el.#m(move |_event, window, cx| {
                match hot_emit_click(&backend, &cl, window, cx) {
                    ::std::result::Result::Ok(v) => v.as_bool().unwrap_or(false),
                    ::std::result::Result::Err(_) => false,
                }
            })
        }
    }
}

/// A `window.<method>(cx, |builder, window, cx| builder..)` helper: `node` wraps the builder the
/// closure receives, `take` gets it back, `fallback` is used when the closure fails.
fn window_builder(
    part: &mut KitPart,
    path: &'static str,
    kit: &Path,
    method: &str,
    variant: &str,
    fallback: TokenStream2,
) {
    let m = ident(method);
    let v = ident(variant);
    let what = format!("window.{method}");
    let back = format!(
        "the `{method}` builder must return the {}",
        variant.to_lowercase()
    );
    host_fn(
        part,
        path,
        quote! {
            use #kit::component::WindowExt as _;
            let cl = hot_arg_last_closure(args, #what)?;
            let backend = ctx.backend.clone();
            let window = ctx
                .window
                .as_deref_mut()
                .ok_or_else(|| format!("`{}` needs `&mut Window`", #what))?;
            hot_kit_require_root(window, #what)?;
            window.#m(ctx.cx, move |built, window, cx| {
                let node = hot_ui::RtVal::Node(BuiltNode::Custom(::std::boxed::Box::new(
                    KitNode::#v(built),
                )));
                let call_args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>> =
                    vec![node, hot_ui::RtVal::Window, hot_ui::RtVal::Cx]
                        .into_iter()
                        .take(cl.arity())
                        .collect();
                let out = hot_ui::dispatch::invoke_event_closure(
                    &backend,
                    &cl,
                    call_args,
                    ::std::option::Option::Some(window),
                    cx,
                );
                match out.map(hot_kit_take) {
                    ::std::result::Result::Ok(::std::option::Option::Some(KitNode::#v(built))) => built,
                    ::std::result::Result::Ok(_) => {
                        use #kit::ParentElement as _;
                        (#fallback).child(hot_kit_error_element(#back))
                    }
                    ::std::result::Result::Err(e) => {
                        use #kit::ParentElement as _;
                        (#fallback).child(hot_kit_error_element(&e))
                    }
                }
            });
            ::std::result::Result::Ok(hot_ui::RtVal::Data(hot_ui::HotVal::Unit))
        },
    );
}

pub(super) fn part(kit: &Path) -> KitPart {
    let mut part = KitPart::default();
    part.items.extend(quote! {
        /// The window helpers live in gpui-kit's `Root`; without it they would panic.
        #[allow(missing_docs, dead_code, unused_variables, clippy::all)]
        fn hot_kit_require_root(
            window: &#kit::Window,
            what: &str,
        ) -> ::std::result::Result<(), ::std::string::String> {
            match window.root::<#kit::component::Root>() {
                ::std::option::Option::Some(::std::option::Option::Some(_)) => ::std::result::Result::Ok(()),
                _ => ::std::result::Result::Err(format!(
                    "`{what}` needs the window's root view to be gpui-kit's `Root`"
                )),
            }
        }
    });

    // DialogFooter
    part.merge(widget(
        kit,
        Widget {
            variant: "DialogFooter",
            ctor: "dialog_footer_node",
            ty: quote! { #kit::component::dialog::DialogFooter },
            label: "DialogFooter",
            not_element: false,
            families: &[Family::Styled, Family::Parent],
            arms: quote! {},
            methods: &[],
        },
    ));
    ctor_fn(
        &mut part,
        "DialogFooter::new",
        "dialog_footer_node",
        quote! { #kit::component::dialog::DialogFooter::new() },
    );

    // Popover
    let l = "Popover";
    let mut arms = quote! {
        "trigger" => {
            let arg = args
                .into_iter()
                .next()
                .ok_or_else(|| "`Popover::trigger` expects a Button, Tab or Checkbox".to_string())?;
            match hot_kit_take(arg) {
                ::std::option::Option::Some(KitNode::Button(b)) => el.trigger(b),
                ::std::option::Option::Some(KitNode::Tab(t)) => el.trigger(t),
                ::std::option::Option::Some(KitNode::Checkbox(c)) => el.trigger(c),
                _ => {
                    return ::std::result::Result::Err(
                        "`Popover::trigger` expects a Button, Tab or Checkbox".to_string(),
                    );
                }
            }
        }
        "content" => {
            let cl = hot_arg_closure(args, "Popover::content")?;
            let backend = ctx.backend.clone();
            el.content(move |_state, window, cx| {
                // The popover's own state is not exposed to hot views: the first parameter
                // is `()`.
                let call_args: ::std::vec::Vec<hot_ui::RtVal<GpuiBackend>> = vec![
                    hot_ui::RtVal::Data(hot_ui::HotVal::Unit),
                    hot_ui::RtVal::Window,
                    hot_ui::RtVal::Cx,
                ]
                .into_iter()
                .take(cl.arity())
                .collect();
                match hot_ui::dispatch::invoke_event_closure(
                    &backend,
                    &cl,
                    call_args,
                    ::std::option::Option::Some(window),
                    cx,
                )
                .and_then(rt_to_any_element)
                {
                    ::std::result::Result::Ok(e) => e,
                    ::std::result::Result::Err(e) => hot_kit_error_element(&e),
                }
            })
        }
    };
    for (m, a) in [
        ("anchor", Arg::Anchor),
        ("offset", Arg::Pixels),
        ("arrow", Arg::Bool),
        ("mouse_button", Arg::MouseButton),
        ("default_open", Arg::Bool),
        ("open", Arg::Bool),
        ("overlay_closable", Arg::Bool),
        ("appearance", Arg::Bool),
    ] {
        arms.extend(arm(l, m, a));
    }
    arms.extend(payload_arm(l, "on_open_change", Payload::Bool));
    part.merge(widget(
        kit,
        Widget {
            variant: "Popover",
            ctor: "popover_node",
            ty: quote! { #kit::component::popover::Popover },
            label: l,
            not_element: false,
            families: &[Family::Styled, Family::Parent],
            arms,
            methods: &[
                "trigger",
                "content",
                "anchor",
                "offset",
                "arrow",
                "mouse_button",
                "default_open",
                "open",
                "overlay_closable",
                "appearance",
                "on_open_change",
            ],
        },
    ));
    ctor_fn(
        &mut part,
        "Popover::new",
        "popover_node",
        quote! { #kit::component::popover::Popover::new(hot_arg_id(&args, "Popover::new")?) },
    );

    // PopupMenu (the recorder a `.context_menu(..)` closure receives)
    part.merge(widget(
        kit,
        Widget {
            variant: "PopupMenu",
            ctor: "popup_menu_node",
            ty: quote! { HotPopupMenu },
            label: "PopupMenu",
            not_element: true,
            families: &[],
            arms: quote! {
                "item" => {
                    let arg = args
                        .into_iter()
                        .next()
                        .ok_or_else(|| "`PopupMenu::item` expects a PopupMenuItem".to_string())?;
                    let item = match hot_kit_take(arg) {
                        ::std::option::Option::Some(KitNode::PopupMenuItem(i)) => i,
                        _ => {
                            return ::std::result::Result::Err(
                                "`PopupMenu::item` expects a PopupMenuItem".to_string(),
                            );
                        }
                    };
                    let mut el = el;
                    el.0.push(HotMenuOp::Item(item));
                    el
                }
                "separator" => {
                    let mut el = el;
                    el.0.push(HotMenuOp::Separator);
                    el
                }
                "label" => {
                    let s = hot_arg_str(&args, "PopupMenu::label")?;
                    let mut el = el;
                    el.0.push(HotMenuOp::Label(s));
                    el
                }
                "link" => {
                    let label = hot_arg_str(&args, "PopupMenu::link")?;
                    let href = hot_arg_str(args.get(1..).unwrap_or(&[]), "PopupMenu::link")?;
                    let mut el = el;
                    el.0.push(HotMenuOp::Link(label, href.to_string()));
                    el
                }
                "min_w" => {
                    let w = hot_arg_pixels(&args, "PopupMenu::min_w")?;
                    let mut el = el;
                    el.0.push(HotMenuOp::MinW(w));
                    el
                }
                "max_w" => {
                    let w = hot_arg_pixels(&args, "PopupMenu::max_w")?;
                    let mut el = el;
                    el.0.push(HotMenuOp::MaxW(w));
                    el
                }
                "max_h" => {
                    let h = hot_arg_pixels(&args, "PopupMenu::max_h")?;
                    let mut el = el;
                    el.0.push(HotMenuOp::MaxH(h));
                    el
                }
                "scrollable" => {
                    let b = hot_arg_bool(&args, "PopupMenu::scrollable")?;
                    let mut el = el;
                    el.0.push(HotMenuOp::Scrollable(b));
                    el
                }
                "external_link_icon" => {
                    let b = hot_arg_bool(&args, "PopupMenu::external_link_icon")?;
                    let mut el = el;
                    el.0.push(HotMenuOp::ExternalLinkIcon(b));
                    el
                }
            },
            methods: &[
                "item",
                "separator",
                "label",
                "link",
                "min_w",
                "max_w",
                "max_h",
                "scrollable",
                "external_link_icon",
            ],
        },
    ));

    // PopupMenuItem
    let l = "PopupMenuItem";
    let mut arms = quote! {};
    for (m, a) in [
        ("icon", Arg::Icon),
        ("disabled", Arg::Bool),
        ("checked", Arg::Bool),
    ] {
        arms.extend(arm(l, m, a));
    }
    arms.extend(click_arm(l, "on_click"));
    part.merge(widget(
        kit,
        Widget {
            variant: "PopupMenuItem",
            ctor: "popup_menu_item_node",
            ty: quote! { #kit::component::menu::PopupMenuItem },
            label: l,
            not_element: true,
            families: &[],
            arms,
            methods: &["icon", "disabled", "checked", "on_click"],
        },
    ));
    for (path, f) in [
        ("PopupMenuItem::new", "new"),
        ("PopupMenuItem::label", "label"),
    ] {
        let f = ident(f);
        ctor_fn(
            &mut part,
            path,
            "popup_menu_item_node",
            quote! { #kit::component::menu::PopupMenuItem::#f(hot_arg_str(&args, #path)?) },
        );
    }
    ctor_fn(
        &mut part,
        "PopupMenuItem::separator",
        "popup_menu_item_node",
        quote! { #kit::component::menu::PopupMenuItem::separator() },
    );
    ctor_fn(
        &mut part,
        "PopupMenuItem::link",
        "popup_menu_item_node",
        quote! {{
            let label = hot_arg_str(&args, "PopupMenuItem::link")?;
            let href = hot_arg_str(args.get(1..).unwrap_or(&[]), "PopupMenuItem::link")?;
            #kit::component::menu::PopupMenuItem::link(label, href.to_string())
        }},
    );

    // Dialog
    let l = "Dialog";
    let mut arms = quote! {};
    for (m, a) in [
        ("title", Arg::Element),
        ("footer", Arg::Element),
        ("close_button", Arg::Bool),
        ("margin_top", Arg::Pixels),
        ("centered", Arg::None),
        ("w", Arg::Pixels),
        ("width", Arg::Pixels),
        ("max_w", Arg::Pixels),
        ("overlay", Arg::Bool),
        ("overlay_closable", Arg::Bool),
        ("keyboard", Arg::Bool),
    ] {
        arms.extend(arm(l, m, a));
    }
    arms.extend(click_arm(l, "on_close"));
    arms.extend(confirm_arm(l, "on_ok"));
    arms.extend(confirm_arm(l, "on_cancel"));
    part.merge(widget(
        kit,
        Widget {
            variant: "Dialog",
            ctor: "dialog_node",
            ty: quote! { #kit::component::dialog::Dialog },
            label: l,
            not_element: false,
            families: &[Family::Styled, Family::Parent],
            arms,
            methods: &[
                "title",
                "footer",
                "close_button",
                "margin_top",
                "centered",
                "w",
                "width",
                "max_w",
                "overlay",
                "overlay_closable",
                "keyboard",
                "on_close",
                "on_ok",
                "on_cancel",
            ],
        },
    ));

    // AlertDialog
    let l = "AlertDialog";
    let mut arms = quote! {};
    for (m, a) in [
        ("title", Arg::Element),
        ("description", Arg::Element),
        ("footer", Arg::Element),
        ("icon", Arg::Element),
        ("confirm", Arg::None),
        ("ok_text", Arg::Str),
        ("cancel_text", Arg::Str),
        ("show_cancel", Arg::Bool),
        ("width", Arg::Pixels),
        ("close_button", Arg::Bool),
        ("keyboard", Arg::Bool),
        ("margin_top", Arg::Pixels),
        ("centered", Arg::None),
    ] {
        arms.extend(arm(l, m, a));
    }
    arms.extend(click_arm(l, "on_close"));
    arms.extend(confirm_arm(l, "on_ok"));
    arms.extend(confirm_arm(l, "on_cancel"));
    part.merge(widget(
        kit,
        Widget {
            variant: "AlertDialog",
            ctor: "alert_dialog_node",
            ty: quote! { #kit::component::dialog::AlertDialog },
            label: l,
            not_element: false,
            families: &[Family::Styled, Family::Parent],
            arms,
            methods: &[
                "title",
                "description",
                "footer",
                "icon",
                "confirm",
                "ok_text",
                "cancel_text",
                "show_cancel",
                "width",
                "close_button",
                "keyboard",
                "margin_top",
                "centered",
                "on_close",
                "on_ok",
                "on_cancel",
            ],
        },
    ));

    // Notification
    let l = "Notification";
    let mut arms = quote! {};
    for (m, a) in [
        ("message", Arg::Str),
        ("title", Arg::Str),
        ("icon", Arg::Icon),
        ("autohide", Arg::Bool),
    ] {
        arms.extend(arm(l, m, a));
    }
    arms.extend(click_arm(l, "on_click"));
    part.merge(widget(
        kit,
        Widget {
            variant: "Notification",
            ctor: "notification_node",
            ty: quote! { #kit::component::notification::Notification },
            label: l,
            not_element: true,
            families: &[Family::Styled],
            arms,
            methods: &["message", "title", "icon", "autohide", "on_click"],
        },
    ));
    ctor_fn(
        &mut part,
        "Notification::new",
        "notification_node",
        quote! { #kit::component::notification::Notification::new() },
    );
    for (path, f) in [
        ("Notification::info", "info"),
        ("Notification::success", "success"),
        ("Notification::warning", "warning"),
        ("Notification::error", "error"),
    ] {
        let f = ident(f);
        ctor_fn(
            &mut part,
            path,
            "notification_node",
            quote! { #kit::component::notification::Notification::#f(hot_arg_str(&args, #path)?) },
        );
    }

    // Window helpers
    window_builder(
        &mut part,
        "__window::open_dialog",
        kit,
        "open_dialog",
        "Dialog",
        quote! { #kit::component::dialog::Dialog::new(cx) },
    );
    window_builder(
        &mut part,
        "__window::open_alert_dialog",
        kit,
        "open_alert_dialog",
        "AlertDialog",
        quote! { #kit::component::dialog::AlertDialog::new(cx) },
    );
    host_fn(
        &mut part,
        "__window::push_notification",
        quote! {
            use #kit::component::WindowExt as _;
            let arg = args
                .into_iter()
                .next()
                .ok_or_else(|| "`window.push_notification(note, cx)` expects a notification".to_string())?;
            let note = if let ::std::option::Option::Some(s) = arg.as_hot().and_then(hot_ui::HotVal::as_str) {
                #kit::component::notification::Notification::from(s.to_string())
            } else {
                match hot_kit_take(arg) {
                    ::std::option::Option::Some(KitNode::Notification(n)) => n,
                    _ => {
                        return ::std::result::Result::Err(
                            "`window.push_notification(note, cx)` expects a Notification or a string"
                                .to_string(),
                        );
                    }
                }
            };
            let window = ctx
                .window
                .as_deref_mut()
                .ok_or_else(|| "`window.push_notification` needs `&mut Window`".to_string())?;
            hot_kit_require_root(window, "window.push_notification")?;
            window.push_notification(note, ctx.cx);
            ::std::result::Result::Ok(hot_ui::RtVal::Data(hot_ui::HotVal::Unit))
        },
    );
    for (path, m) in [
        ("__window::close_dialog", "close_dialog"),
        ("__window::close_all_dialogs", "close_all_dialogs"),
        ("__window::clear_notifications", "clear_notifications"),
    ] {
        let mi = ident(m);
        let what = format!("window.{m}");
        host_fn(
            &mut part,
            path,
            quote! {
                use #kit::component::WindowExt as _;
                let window = ctx
                    .window
                    .as_deref_mut()
                    .ok_or_else(|| format!("`{}` needs `&mut Window`", #what))?;
            hot_kit_require_root(window, #what)?;
                window.#mi(ctx.cx);
                ::std::result::Result::Ok(hot_ui::RtVal::Data(hot_ui::HotVal::Unit))
            },
        );
    }
    host_fn(
        &mut part,
        "__window::has_active_dialog",
        quote! {
            use #kit::component::WindowExt as _;
            let window = ctx
                .window
                .as_deref_mut()
                .ok_or_else(|| "`window.has_active_dialog` needs `&mut Window`".to_string())?;
            hot_kit_require_root(window, "window.has_active_dialog")?;
            let open = window.has_active_dialog(ctx.cx);
            ::std::result::Result::Ok(hot_ui::RtVal::Data(hot_ui::HotVal::Bool(open)))
        },
    );
    // The window helpers are methods in a hot view, not paths.
    part.fns.retain(|f| !f.starts_with("__window::"));
    part.methods.extend([
        "open_dialog",
        "open_alert_dialog",
        "push_notification",
        "close_dialog",
        "close_all_dialogs",
        "clear_notifications",
        "has_active_dialog",
    ]);

    part
}
