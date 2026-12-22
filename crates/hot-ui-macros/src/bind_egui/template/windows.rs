// Containers that float or dock: `Window`, `Panel` and `CentralPanel`, `Area`, `Modal`,
// `ComboBox`, `MenuBar` and `Popup`. Owned builders (the node holds the egui value and applies
// a method at once), except `Window::open(&mut bool)` and `Panel::show_collapsible(ui, &mut
// bool, ..)`, which take a place: the window node keeps it and showing writes it back.
//
// `Window`, `Area` and `Modal` show on the `egui::Context` (`.show(ctx, |ui| ..)`, `ctx` from
// `ui.ctx()` or a `&egui::Context` parameter); the others on a `ui`.
//
// To add one: a `NodeKind` variant (`nodes.rs`), names in `FnM` and `NodeM`, then arms in
// `hot_window_ctor` and `hot_window_call`.

/// `Window::new(..)` and the place of its `.open(&mut bool)`.
pub struct HotWindow {
    /// The window.
    pub window: __egui::Window<'static>,
    /// `.open(&mut open)`.
    pub open: ::std::option::Option<hot_ui::HotPlace>,
}

/// `egui::ModalResponse<R>` with the closure's value as data.
#[derive(Clone)]
pub struct ModalResponse {
    /// The response of the modal's contents.
    pub response: __egui::Response,
    /// The response of the backdrop (a click there is a click outside the modal).
    pub backdrop_response: __egui::Response,
    /// What the closure returned.
    pub inner: hot_ui::HotVal,
    /// `.should_close()`.
    pub should_close: bool,
}

/// The backend and app context of a call, for a closure shown on the `Context` (no `ui`
/// needed).
pub fn hot_backend_cx<'c, 'a>(
    ctx: &'c mut hot_ui::Ctx<'a, EguiBackend>,
) -> (&'a EguiBackend, &'c mut ()) {
    (ctx.backend, &mut *ctx.cx)
}

/// The `egui::Context` argument `i` of `call`, made known to `run_failed`
/// ([`hot_track_context`]).
pub fn hot_egui_context<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::Context, ::std::string::String> {
    let c: __egui::Context = hot_opaque(args, call, i, "the egui Context (`ui.ctx()`)")?;
    hot_track_context(&c);
    ::std::result::Result::Ok(c)
}

/// Constructs a window-like node for `f`; `Ok(None)` when `f` is not one.
pub fn hot_window_ctor<S: ArgSource + ?Sized>(
    f: FnM,
    args: &S,
) -> ::std::result::Result<::std::option::Option<EguiNode>, ::std::string::String> {
    let c = f.name();
    let kind = match f {
        FnM::WindowNew => {
            hot_arity(args, c, 1)?;
            NodeKind::Window(HotWindow {
                window: __egui::Window::new(hot_widget_text(args, c, 0)?),
                open: ::std::option::Option::None,
            })
        }
        FnM::PanelLeft | FnM::PanelRight | FnM::PanelTop | FnM::PanelBottom => {
            hot_arity(args, c, 1)?;
            let salt = hot_salt(args, c, 0)?;
            NodeKind::Panel(match f {
                FnM::PanelLeft => __egui::Panel::left(salt),
                FnM::PanelRight => __egui::Panel::right(salt),
                FnM::PanelTop => __egui::Panel::top(salt),
                _ => __egui::Panel::bottom(salt),
            })
        }
        FnM::CentralPanelDefault => {
            hot_arity(args, c, 0)?;
            NodeKind::CentralPanel(__egui::CentralPanel::default())
        }
        FnM::CentralPanelNoFrame => {
            hot_arity(args, c, 0)?;
            NodeKind::CentralPanel(__egui::CentralPanel::no_frame())
        }
        FnM::CentralPanelDefaultMargins => {
            hot_arity(args, c, 0)?;
            NodeKind::CentralPanel(__egui::CentralPanel::default_margins())
        }
        FnM::AreaNew => {
            hot_arity(args, c, 1)?;
            NodeKind::Area(__egui::Area::new(hot_opaque(args, c, 0, "an Id")?))
        }
        FnM::ModalNew => {
            hot_arity(args, c, 1)?;
            NodeKind::Modal(__egui::Modal::new(hot_opaque(args, c, 0, "an Id")?))
        }
        FnM::ComboBoxFromLabel => {
            hot_arity(args, c, 1)?;
            NodeKind::ComboBox(__egui::ComboBox::from_label(hot_widget_text(args, c, 0)?))
        }
        FnM::ComboBoxFromIdSalt => {
            hot_arity(args, c, 1)?;
            NodeKind::ComboBox(__egui::ComboBox::from_id_salt(hot_salt(args, c, 0)?))
        }
        FnM::ComboBoxNew => {
            hot_arity(args, c, 2)?;
            NodeKind::ComboBox(__egui::ComboBox::new(
                hot_salt(args, c, 0)?,
                hot_widget_text(args, c, 1)?,
            ))
        }
        FnM::MenuBarNew | FnM::MenuBarDefault => {
            hot_arity(args, c, 0)?;
            NodeKind::MenuBar(__egui::MenuBar::new())
        }
        FnM::PopupFromResponse | FnM::PopupMenu | FnM::PopupContextMenu => {
            hot_arity(args, c, 1)?;
            let r: __egui::Response = hot_opaque(args, c, 0, "a Response")?;
            NodeKind::Popup(match f {
                FnM::PopupFromResponse => __egui::Popup::from_response(&r),
                FnM::PopupMenu => __egui::Popup::menu(&r),
                _ => __egui::Popup::context_menu(&r),
            })
        }
        _ => return ::std::result::Result::Ok(::std::option::Option::None),
    };
    ::std::result::Result::Ok(::std::option::Option::Some(EguiNode::new(kind)))
}

/// Applies builder method `m` to a window-like node, or shows it.
pub fn hot_window_call(
    kind: NodeKind,
    m: NodeM,
    method: &str,
    args: &mut hot_ui::Args<'_, EguiBackend>,
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<NodeOut, ::std::string::String> {
    let a = &*args;
    let c = method;
    let unknown = |ty: &str| hot_unknown_node_method(method, ty);
    let next = match kind {
        NodeKind::Window(mut w) => {
            w.window = match m {
                NodeM::Show => return hot_show_window(w, a, c, ctx),
                NodeM::Open => {
                    w.open = ::std::option::Option::Some(hot_place(a, c, 0, "`&mut bool`")?);
                    w.window
                }
                NodeM::Id => w.window.id(hot_opaque(a, c, 0, "an Id")?),
                NodeM::Enabled => w.window.enabled(hot_bool(a, c, 0)?),
                NodeM::Interactable => w.window.interactable(hot_bool(a, c, 0)?),
                NodeM::Movable => w.window.movable(hot_bool(a, c, 0)?),
                NodeM::Collapsible => w.window.collapsible(hot_bool(a, c, 0)?),
                NodeM::Resizable => w.window.resizable(hot_vec2b(a, c, 0)?),
                NodeM::TitleBar => w.window.title_bar(hot_bool(a, c, 0)?),
                NodeM::DefaultOpen => w.window.default_open(hot_bool(a, c, 0)?),
                NodeM::DefaultPos => w.window.default_pos(hot_pos(a, c, 0, HotNum::Coord)?),
                NodeM::FixedPos => w.window.fixed_pos(hot_pos(a, c, 0, HotNum::Coord)?),
                NodeM::CurrentPos => w.window.current_pos(hot_pos(a, c, 0, HotNum::Coord)?),
                NodeM::DefaultSize => w.window.default_size(hot_num2(a, c, 0, HotNum::AtLeast32)?),
                NodeM::FixedSize => w.window.fixed_size(hot_vec2_any(a, c, 0)?),
                NodeM::DefaultWidth => w.window.default_width(hot_num(a, c, 0, HotNum::AtLeast32)?),
                NodeM::DefaultHeight => w.window.default_height(hot_num(a, c, 0, HotNum::NotNegInf)?),
                NodeM::MinWidth => w.window.min_width(hot_f32_any(a, c, 0)?),
                NodeM::MinHeight => w.window.min_height(hot_f32_any(a, c, 0)?),
                NodeM::MaxWidth => w.window.max_width(hot_f32_any(a, c, 0)?),
                NodeM::MaxHeight => w.window.max_height(hot_f32_any(a, c, 0)?),
                NodeM::MinSize => w.window.min_size(hot_vec2_any(a, c, 0)?),
                NodeM::MaxSize => w.window.max_size(hot_vec2_any(a, c, 0)?),
                NodeM::Anchor => {
                    hot_arity(a, c, 2)?;
                    w.window
                        .anchor(hot_opaque(a, c, 0, "an Align2")?, hot_num2(a, c, 1, HotNum::Coord)?)
                }
                NodeM::Pivot => w.window.pivot(hot_opaque(a, c, 0, "an Align2")?),
                NodeM::Constrain => w.window.constrain(hot_bool(a, c, 0)?),
                NodeM::Frame => w.window.frame(hot_opaque(a, c, 0, "a Frame")?),
                NodeM::Scroll => w.window.scroll(hot_vec2b(a, c, 0)?),
                NodeM::Hscroll => w.window.hscroll(hot_bool(a, c, 0)?),
                NodeM::Vscroll => w.window.vscroll(hot_bool(a, c, 0)?),
                NodeM::AutoSized => w.window.auto_sized(),
                NodeM::Order => w.window.order(hot_enum(a, c, 0, "Order")?),
                NodeM::FadeIn => w.window.fade_in(hot_bool(a, c, 0)?),
                NodeM::FadeOut => w.window.fade_out(hot_bool(a, c, 0)?),
                _ => return ::std::result::Result::Err(unknown("Window")),
            };
            NodeKind::Window(w)
        }
        NodeKind::Panel(p) => NodeKind::Panel(match m {
            NodeM::Show | NodeM::ShowInside => {
                hot_arity(a, c, 2)?;
                hot_expect_ui(a, c, 0)?;
                let closure = hot_closure(a, c, 1)?;
                let (ui, backend, cx) = hot_split_ctx(ctx, c)?;
                let mut err = ::std::option::Option::None;
                let r = p.show(ui, |child| {
                    hot_run_ui_closure(backend, &closure, child, cx, &mut err)
                });
                return hot_after_closure(
                    NodeOut::Value(hot_opaque_val(InnerResponse::new(r.inner, r.response))),
                    err,
                );
            }
            NodeM::ShowCollapsible => {
                hot_arity(a, c, 3)?;
                hot_expect_ui(a, c, 0)?;
                let place = hot_place(a, c, 1, "`&mut bool`")?;
                let closure = hot_closure(a, c, 2)?;
                let (ui, backend, cx) = hot_split_ctx(ctx, c)?;
                let mut err = ::std::option::Option::None;
                let r = hot_with_place::<bool, _>(&place, c, |open| {
                    p.show_collapsible(ui, open, |child| {
                        hot_run_ui_closure(backend, &closure, child, cx, &mut err)
                    })
                })?;
                return hot_after_closure(
                    NodeOut::Value(hot_inner_opt(r.map(|r| (r.inner, r.response)))),
                    err,
                );
            }
            NodeM::Resizable => p.resizable(hot_bool(a, c, 0)?),
            NodeM::ShowSeparatorLine => p.show_separator_line(hot_bool(a, c, 0)?),
            NodeM::DefaultSize => p.default_size(hot_num(a, c, 0, HotNum::Step)?),
            NodeM::MinSize => p.min_size(hot_num(a, c, 0, HotNum::Step)?),
            NodeM::MaxSize => p.max_size(hot_num(a, c, 0, HotNum::NotNegInf)?),
            NodeM::ExactSize => p.exact_size(hot_num(a, c, 0, HotNum::Step)?),
            NodeM::Frame => p.frame(hot_opaque(a, c, 0, "a Frame")?),
            NodeM::DragToOpen => p.drag_to_open(hot_bool(a, c, 0)?),
            _ => return ::std::result::Result::Err(unknown("Panel")),
        }),
        NodeKind::CentralPanel(p) => NodeKind::CentralPanel(match m {
            NodeM::Show | NodeM::ShowInside => {
                hot_arity(a, c, 2)?;
                hot_expect_ui(a, c, 0)?;
                let closure = hot_closure(a, c, 1)?;
                let (ui, backend, cx) = hot_split_ctx(ctx, c)?;
                let mut err = ::std::option::Option::None;
                let r = p.show(ui, |child| {
                    hot_run_ui_closure(backend, &closure, child, cx, &mut err)
                });
                return hot_after_closure(
                    NodeOut::Value(hot_opaque_val(InnerResponse::new(r.inner, r.response))),
                    err,
                );
            }
            NodeM::Frame => p.frame(hot_opaque(a, c, 0, "a Frame")?),
            _ => return ::std::result::Result::Err(unknown("CentralPanel")),
        }),
        NodeKind::Area(ar) => NodeKind::Area(match m {
            NodeM::Show => {
                hot_arity(a, c, 2)?;
                let ectx = hot_egui_context(a, c, 0)?;
                let closure = hot_closure(a, c, 1)?;
                let (backend, cx) = hot_backend_cx(ctx);
                let mut err = ::std::option::Option::None;
                let r = ar.show(&ectx, |child| {
                    hot_run_ui_closure(backend, &closure, child, cx, &mut err)
                });
                return hot_after_closure(
                    NodeOut::Value(hot_opaque_val(InnerResponse::new(r.inner, r.response))),
                    err,
                );
            }
            NodeM::Movable => ar.movable(hot_bool(a, c, 0)?),
            NodeM::Interactable => ar.interactable(hot_bool(a, c, 0)?),
            NodeM::Enabled => ar.enabled(hot_bool(a, c, 0)?),
            NodeM::Sense => ar.sense(hot_opaque(a, c, 0, "a Sense")?),
            NodeM::Order => ar.order(hot_enum(a, c, 0, "Order")?),
            NodeM::DefaultPos => ar.default_pos(hot_pos(a, c, 0, HotNum::Coord)?),
            NodeM::FixedPos => ar.fixed_pos(hot_pos(a, c, 0, HotNum::Coord)?),
            NodeM::CurrentPos => ar.current_pos(hot_pos(a, c, 0, HotNum::Coord)?),
            NodeM::DefaultSize => ar.default_size(hot_num2(a, c, 0, HotNum::AtLeast32)?),
            NodeM::Pivot => ar.pivot(hot_opaque(a, c, 0, "an Align2")?),
            NodeM::Anchor => {
                hot_arity(a, c, 2)?;
                ar.anchor(hot_opaque(a, c, 0, "an Align2")?, hot_num2(a, c, 1, HotNum::Coord)?)
            }
            NodeM::Constrain => ar.constrain(hot_bool(a, c, 0)?),
            NodeM::FadeIn => ar.fade_in(hot_bool(a, c, 0)?),
            _ => return ::std::result::Result::Err(unknown("Area")),
        }),
        NodeKind::Modal(md) => NodeKind::Modal(match m {
            NodeM::Show => {
                hot_arity(a, c, 2)?;
                let ectx = hot_egui_context(a, c, 0)?;
                let closure = hot_closure(a, c, 1)?;
                let (backend, cx) = hot_backend_cx(ctx);
                let mut err = ::std::option::Option::None;
                let r = md.show(&ectx, |child| {
                    hot_run_ui_closure(backend, &closure, child, cx, &mut err)
                });
                let should_close = r.should_close();
                return hot_after_closure(
                    NodeOut::Value(hot_opaque_val(ModalResponse {
                        response: r.response,
                        backdrop_response: r.backdrop_response,
                        inner: r.inner,
                        should_close,
                    })),
                    err,
                );
            }
            NodeM::Frame => md.frame(hot_opaque(a, c, 0, "a Frame")?),
            NodeM::BackdropColor => md.backdrop_color(hot_color(a, c, 0)?),
            _ => return ::std::result::Result::Err(unknown("Modal")),
        }),
        NodeKind::ComboBox(cb) => NodeKind::ComboBox(match m {
            NodeM::ShowUi => {
                hot_arity(a, c, 2)?;
                hot_expect_ui(a, c, 0)?;
                let closure = hot_closure(a, c, 1)?;
                let (ui, backend, cx) = hot_split_ctx(ctx, c)?;
                let mut err = ::std::option::Option::None;
                let r = cb.show_ui(ui, |child| {
                    hot_run_ui_closure(backend, &closure, child, cx, &mut err)
                });
                let inner = hot_ui::HotVal::Opt(r.inner.map(::std::boxed::Box::new));
                return hot_after_closure(
                    NodeOut::Value(hot_opaque_val(InnerResponse::new(inner, r.response))),
                    err,
                );
            }
            NodeM::ShowIndex => {
                hot_arity(a, c, 4)?;
                hot_expect_ui(a, c, 0)?;
                let place = hot_place(a, c, 1, "`&mut usize`")?;
                let len = hot_list_len(a, c, 2)?;
                let closure = hot_closure(a, c, 3)?;
                let (ui, backend, cx) = hot_split_ctx(ctx, c)?;
                let err = ::std::cell::RefCell::new(::std::option::Option::None);
                let cx = ::std::cell::RefCell::new(cx);
                let get = |i: usize| -> __egui::WidgetText {
                    if err.borrow().is_some() {
                        return __egui::WidgetText::default();
                    }
                    let arg = hot_ui::RtVal::Data(hot_ui::HotVal::Int(i as i64));
                    let out = hot_ui::call_closure_in_run(
                        backend,
                        &closure,
                        vec![arg],
                        ::std::option::Option::None,
                        &mut **cx.borrow_mut(),
                    );
                    let text = out.and_then(|v| {
                        v.as_hot()
                            .and_then(hot_to_widget_text)
                            .ok_or_else(|| "`show_index` text closure must return text".to_string())
                    });
                    match text {
                        ::std::result::Result::Ok(t) => t,
                        ::std::result::Result::Err(e) => {
                            *err.borrow_mut() = ::std::option::Option::Some(e);
                            __egui::WidgetText::default()
                        }
                    }
                };
                let r =
                    hot_with_place::<usize, _>(&place, c, |sel| cb.show_index(ui, sel, len, get))?;
                return hot_after_closure(NodeOut::Value(hot_opaque_val(r)), err.into_inner());
            }
            NodeM::SelectedText => cb.selected_text(hot_widget_text(a, c, 0)?),
            NodeM::Width => cb.width(hot_num(a, c, 0, HotNum::Step)?),
            NodeM::Height => cb.height(hot_f32_any(a, c, 0)?),
            NodeM::WrapMode => cb.wrap_mode(hot_enum(a, c, 0, "TextWrapMode")?),
            NodeM::Wrap => cb.wrap(),
            NodeM::Truncate => cb.truncate(),
            NodeM::CloseBehavior => cb.close_behavior(hot_enum(a, c, 0, "PopupCloseBehavior")?),
            _ => return ::std::result::Result::Err(unknown("ComboBox")),
        }),
        NodeKind::MenuBar(mb) => match m {
            NodeM::Ui => {
                hot_arity(a, c, 2)?;
                hot_expect_ui(a, c, 0)?;
                let closure = hot_closure(a, c, 1)?;
                let (ui, backend, cx) = hot_split_ctx(ctx, c)?;
                let mut err = ::std::option::Option::None;
                let r = mb.ui(ui, |child| {
                    hot_run_ui_closure(backend, &closure, child, cx, &mut err)
                });
                return hot_after_closure(
                    NodeOut::Value(hot_opaque_val(InnerResponse::new(r.inner, r.response))),
                    err,
                );
            }
            _ => return ::std::result::Result::Err(unknown("MenuBar")),
        },
        NodeKind::Popup(p) => NodeKind::Popup(match m {
            NodeM::Show => {
                hot_arity(a, c, 1)?;
                let closure = hot_closure(a, c, 0)?;
                let (backend, cx) = hot_backend_cx(ctx);
                let mut err = ::std::option::Option::None;
                let r = p.show(|child| hot_run_ui_closure(backend, &closure, child, cx, &mut err));
                return hot_after_closure(
                    NodeOut::Value(hot_inner_opt(r.map(|r| (r.inner, r.response)))),
                    err,
                );
            }
            NodeM::Open => p.open(hot_bool(a, c, 0)?),
            NodeM::CloseBehavior => p.close_behavior(hot_enum(a, c, 0, "PopupCloseBehavior")?),
            NodeM::Gap => p.gap(hot_num(a, c, 0, HotNum::Gap)?),
            NodeM::Width => p.width(hot_num(a, c, 0, HotNum::AtLeast32)?),
            NodeM::AtPointer => p.at_pointer(),
            NodeM::AtPosition => p.at_position(hot_pos(a, c, 0, HotNum::Coord)?),
            NodeM::Frame => p.frame(hot_opaque(a, c, 0, "a Frame")?),
            NodeM::Id => p.id(hot_opaque(a, c, 0, "an Id")?),
            _ => return ::std::result::Result::Err(unknown("Popup")),
        }),
        other => return ::std::result::Result::Err(unknown(other.type_name())),
    };
    ::std::result::Result::Ok(NodeOut::Node(next))
}

/// `Some(InnerResponse { inner, response })` as an interpreted `Option`, or `None`.
pub fn hot_inner_opt(
    r: ::std::option::Option<(hot_ui::HotVal, __egui::Response)>,
) -> hot_ui::RtVal<EguiBackend> {
    hot_data(match r {
        ::std::option::Option::Some((inner, response)) => {
            hot_ui::HotVal::some(hot_val(InnerResponse::new(inner, response)))
        }
        ::std::option::Option::None => hot_ui::HotVal::none(),
    })
}

/// `window.show(ctx, |ui| ..)`: reads the `.open(..)` place, shows, writes it back.
fn hot_show_window(
    w: HotWindow,
    a: &hot_ui::Args<'_, EguiBackend>,
    c: &str,
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<NodeOut, ::std::string::String> {
    hot_arity(a, c, 2)?;
    let ectx = hot_egui_context(a, c, 0)?;
    let closure = hot_closure(a, c, 1)?;
    let (backend, cx) = hot_backend_cx(ctx);
    let mut err = ::std::option::Option::None;
    let HotWindow { window, open } = w;
    let mut show = |window: __egui::Window<'_>| {
        window.show(&ectx, |child| {
            hot_run_ui_closure(backend, &closure, child, cx, &mut err)
        })
    };
    let r = match open {
        ::std::option::Option::Some(place) => {
            hot_with_place::<bool, _>(&place, "Window::open", |open| show(window.open(open)))?
        }
        ::std::option::Option::None => show(window),
    };
    let out = hot_inner_opt(r.map(|r| {
        let inner = hot_ui::HotVal::Opt(r.inner.map(::std::boxed::Box::new));
        (inner, r.response)
    }));
    hot_after_closure(NodeOut::Value(out), err)
}
