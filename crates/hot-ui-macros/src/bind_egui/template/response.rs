// `egui::Response` (an opaque value), and what containers return: `InnerResponse`,
// `CollapsingResponse` and `ScrollAreaOutput`, held as the bridge's own types whose closure
// value is interpreted data. Their methods and fields.
//
// To add a `Response` method: a `RespM` variant (`names.rs`) and an arm in `hot_response_call`.

/// `egui::InnerResponse<R>` with the closure's value as data: `.inner` and `.response`.
#[derive(Clone)]
pub struct InnerResponse {
    /// What the closure returned.
    pub inner: hot_ui::HotVal,
    /// The container's response.
    pub response: __egui::Response,
}

impl InnerResponse {
    /// `InnerResponse { inner, response }`.
    pub fn new(inner: hot_ui::HotVal, response: __egui::Response) -> Self {
        InnerResponse { inner, response }
    }
}

/// `egui::CollapsingResponse<R>` with the body's value as data.
#[derive(Clone)]
pub struct CollapsingResponse {
    /// The header's response.
    pub header_response: __egui::Response,
    /// The body's response (`None` when collapsed).
    pub body_response: ::std::option::Option<__egui::Response>,
    /// What the body closure returned (`None` when collapsed).
    pub body_returned: ::std::option::Option<hot_ui::HotVal>,
    /// 0.0 closed, 1.0 open.
    pub openness: f32,
}

impl CollapsingResponse {
    /// The bridge's copy of an egui `CollapsingResponse`.
    pub fn from_egui(r: __egui::CollapsingResponse<hot_ui::HotVal>) -> Self {
        CollapsingResponse {
            header_response: r.header_response,
            body_response: r.body_response,
            body_returned: r.body_returned,
            openness: r.openness,
        }
    }
}

/// `egui::scroll_area::ScrollAreaOutput<R>` with the closure's value as data.
#[derive(Clone)]
pub struct ScrollAreaOutput {
    /// What the closure returned.
    pub inner: hot_ui::HotVal,
    /// The scroll area's id.
    pub id: __egui::Id,
    /// The size of the content.
    pub content_size: __egui::Vec2,
    /// Where the content was shown.
    pub inner_rect: __egui::Rect,
}

/// A method of a response type; `Ok(None)` when `o` is not one.
pub fn hot_response_method(
    o: &hot_ui::OpaqueVal,
    method: &str,
    args: &[hot_ui::RtVal<EguiBackend>],
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<EguiBackend>>, ::std::string::String>
{
    hot_guarded(ctx, method, |ctx| hot_response_method_unguarded(o, method, args, ctx))
}

fn hot_response_method_unguarded(
    o: &hot_ui::OpaqueVal,
    method: &str,
    args: &[hot_ui::RtVal<EguiBackend>],
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<EguiBackend>>, ::std::string::String>
{
    if let ::std::option::Option::Some(r) = o.downcast_ref::<__egui::Response>() {
        return match RespM::lookup(method) {
            ::std::option::Option::Some(m) => hot_response_call(r, m, args, ctx),
            ::std::option::Option::None => ::std::result::Result::Ok(::std::option::Option::None),
        };
    }
    if let ::std::option::Option::Some(r) = o.downcast_ref::<CollapsingResponse>() {
        let c = method;
        return match RespM::lookup(method) {
            ::std::option::Option::Some(RespM::FullyOpen) => {
                hot_arity(args, c, 0)?;
                hot_ok(hot_data(hot_ui::HotVal::Bool(r.openness >= 1.0)))
            }
            ::std::option::Option::Some(RespM::FullyClosed) => {
                hot_arity(args, c, 0)?;
                hot_ok(hot_data(hot_ui::HotVal::Bool(r.openness <= 0.0)))
            }
            _ => ::std::result::Result::Ok(::std::option::Option::None),
        };
    }
    if let ::std::option::Option::Some(r) = o.downcast_ref::<ModalResponse>() {
        return match RespM::lookup(method) {
            ::std::option::Option::Some(RespM::ShouldClose) => {
                hot_arity(args, method, 0)?;
                hot_ok(hot_data(hot_ui::HotVal::Bool(r.should_close)))
            }
            _ => ::std::result::Result::Ok(::std::option::Option::None),
        };
    }
    ::std::result::Result::Ok(::std::option::Option::None)
}

/// Runs a `Response` method that takes a `|ui| ..` closure (a tooltip, a context menu).
fn hot_response_with_ui<T>(
    args: &[hot_ui::RtVal<EguiBackend>],
    c: &str,
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
    f: impl FnOnce(&mut dyn FnMut(&mut __egui::Ui) -> hot_ui::HotVal) -> T,
) -> ::std::result::Result<T, ::std::string::String> {
    hot_arity(args, c, 1)?;
    let closure = hot_closure(args, c, 0)?;
    let backend = ctx.backend;
    let cx = &mut *ctx.cx;
    let mut err = ::std::option::Option::None;
    let out = f(&mut |ui: &mut __egui::Ui| hot_run_ui_closure(backend, &closure, ui, cx, &mut err));
    hot_after_closure(out, err)
}

/// Calls `Response` method `m`.
pub fn hot_response_call(
    r: &__egui::Response,
    m: RespM,
    args: &[hot_ui::RtVal<EguiBackend>],
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<EguiBackend>>, ::std::string::String>
{
    let c = m.name();
    let flag = |b: bool| -> ::std::result::Result<
        ::std::option::Option<hot_ui::RtVal<EguiBackend>>,
        ::std::string::String,
    > {
        hot_arity(args, c, 0)?;
        hot_ok(hot_data(hot_ui::HotVal::Bool(b)))
    };
    let resp = |r: __egui::Response| hot_ok(hot_opaque_val(r));
    match m {
        RespM::Clicked => flag(r.clicked()),
        RespM::SecondaryClicked => flag(r.secondary_clicked()),
        RespM::MiddleClicked => flag(r.middle_clicked()),
        RespM::DoubleClicked => flag(r.double_clicked()),
        RespM::TripleClicked => flag(r.triple_clicked()),
        RespM::LongTouched => flag(r.long_touched()),
        RespM::ClickedElsewhere => flag(r.clicked_elsewhere()),
        RespM::Hovered => flag(r.hovered()),
        RespM::ContainsPointer => flag(r.contains_pointer()),
        RespM::Highlighted => flag(r.highlighted()),
        RespM::HasFocus => flag(r.has_focus()),
        RespM::GainedFocus => flag(r.gained_focus()),
        RespM::LostFocus => flag(r.lost_focus()),
        RespM::DragStarted => flag(r.drag_started()),
        RespM::Dragged => flag(r.dragged()),
        RespM::DragStopped => flag(r.drag_stopped()),
        RespM::IsPointerButtonDownOn => flag(r.is_pointer_button_down_on()),
        RespM::Changed => flag(r.changed()),
        RespM::Enabled => flag(r.enabled()),
        RespM::Visible => flag(r.visible()),
        RespM::IsTooltipOpen => flag(r.is_tooltip_open()),
        RespM::ContextMenuOpened => flag(r.context_menu_opened()),
        RespM::RequestFocus => {
            hot_arity(args, c, 0)?;
            r.request_focus();
            hot_ok(hot_data(hot_ui::HotVal::Unit))
        }
        RespM::SurrenderFocus => {
            hot_arity(args, c, 0)?;
            r.surrender_focus();
            hot_ok(hot_data(hot_ui::HotVal::Unit))
        }
        RespM::DragDelta => {
            hot_arity(args, c, 0)?;
            hot_ok(hot_opaque_val(r.drag_delta()))
        }
        RespM::HoverPos => {
            hot_arity(args, c, 0)?;
            hot_ok(hot_data(hot_opt_opaque(r.hover_pos())))
        }
        RespM::InteractPointerPos => {
            hot_arity(args, c, 0)?;
            hot_ok(hot_data(hot_opt_opaque(r.interact_pointer_pos())))
        }
        RespM::MarkChanged => {
            hot_arity(args, c, 0)?;
            let mut r = r.clone();
            r.mark_changed();
            resp(r)
        }
        RespM::Highlight => {
            hot_arity(args, c, 0)?;
            resp(r.clone().highlight())
        }
        RespM::OnHoverText => {
            hot_arity(args, c, 1)?;
            resp(r.clone().on_hover_text(hot_widget_text(args, c, 0)?))
        }
        RespM::OnHoverTextAtPointer => {
            hot_arity(args, c, 1)?;
            resp(
                r.clone()
                    .on_hover_text_at_pointer(hot_widget_text(args, c, 0)?),
            )
        }
        RespM::OnDisabledHoverText => {
            hot_arity(args, c, 1)?;
            resp(
                r.clone()
                    .on_disabled_hover_text(hot_widget_text(args, c, 0)?),
            )
        }
        RespM::OnHoverCursor => {
            hot_arity(args, c, 1)?;
            resp(
                r.clone()
                    .on_hover_cursor(hot_enum(args, c, 0, "CursorIcon")?),
            )
        }
        RespM::OnHoverUi => {
            let out = hot_response_with_ui(args, c, ctx, |run| {
                r.clone().on_hover_ui(|ui| {
                    run(ui);
                })
            })?;
            resp(out)
        }
        RespM::OnDisabledHoverUi => {
            let out = hot_response_with_ui(args, c, ctx, |run| {
                r.clone().on_disabled_hover_ui(|ui| {
                    run(ui);
                })
            })?;
            resp(out)
        }
        RespM::OnHoverUiAtPointer => {
            let out = hot_response_with_ui(args, c, ctx, |run| {
                r.clone().on_hover_ui_at_pointer(|ui| {
                    run(ui);
                })
            })?;
            resp(out)
        }
        RespM::ContextMenu => {
            let out = hot_response_with_ui(args, c, ctx, |run| {
                r.context_menu(|ui| {
                    run(ui);
                })
            })?;
            hot_ok(hot_data(hot_opt_opaque(out.map(|ir| {
                InnerResponse::new(hot_ui::HotVal::Unit, ir.response)
            }))))
        }
        RespM::Interact => {
            hot_arity(args, c, 1)?;
            resp(r.interact(hot_opaque(args, c, 0, "a Sense")?))
        }
        RespM::Union => {
            hot_arity(args, c, 1)?;
            let other: __egui::Response = hot_opaque(args, c, 0, "a Response")?;
            if other.layer_id != r.layer_id {
                return ::std::result::Result::Err(::std::string::String::from(
                    "`union` of two responses on different layers (a `Window`, `Area` or popup has its own): egui asserts against it",
                ));
            }
            resp(r.union(other))
        }
        RespM::ScrollToMe => {
            hot_arity(args, c, 1)?;
            let align = hot_arg(args, c, 0, "an Option<Align>", |h| match h {
                hot_ui::HotVal::Opt(::std::option::Option::None) => {
                    ::std::option::Option::Some(::std::option::Option::None)
                }
                hot_ui::HotVal::Opt(::std::option::Option::Some(a)) => {
                    hot_to_enum::<__egui::Align>(a, "Align").map(::std::option::Option::Some)
                }
                _ => ::std::option::Option::None,
            })?;
            r.scroll_to_me(align);
            hot_ok(hot_data(hot_ui::HotVal::Unit))
        }
        RespM::FullyOpen | RespM::FullyClosed | RespM::ShouldClose => {
            ::std::result::Result::Ok(::std::option::Option::None)
        }
    }
}

/// A field of a response type (`response.rect`, `inner.response`, `inner.inner`).
pub fn hot_response_field(
    o: &hot_ui::OpaqueVal,
    field: &str,
) -> ::std::option::Option<hot_ui::HotVal> {
    if let ::std::option::Option::Some(r) = o.downcast_ref::<__egui::Response>() {
        return match field {
            "rect" => ::std::option::Option::Some(hot_val(r.rect)),
            "interact_rect" => ::std::option::Option::Some(hot_val(r.interact_rect)),
            "id" => ::std::option::Option::Some(hot_val(r.id)),
            "sense" => ::std::option::Option::Some(hot_val(r.sense)),
            _ => ::std::option::Option::None,
        };
    }
    if let ::std::option::Option::Some(r) = o.downcast_ref::<InnerResponse>() {
        return match field {
            "inner" => ::std::option::Option::Some(r.inner.clone()),
            "response" => ::std::option::Option::Some(hot_val(r.response.clone())),
            _ => ::std::option::Option::None,
        };
    }
    if let ::std::option::Option::Some(r) = o.downcast_ref::<CollapsingResponse>() {
        return match field {
            "header_response" => ::std::option::Option::Some(hot_val(r.header_response.clone())),
            "body_response" => ::std::option::Option::Some(hot_opt_opaque(r.body_response.clone())),
            "body_returned" => ::std::option::Option::Some(match &r.body_returned {
                ::std::option::Option::Some(v) => hot_ui::HotVal::some(v.clone()),
                ::std::option::Option::None => hot_ui::HotVal::none(),
            }),
            "openness" => ::std::option::Option::Some(hot_ui::HotVal::Float(f64::from(r.openness))),
            _ => ::std::option::Option::None,
        };
    }
    if let ::std::option::Option::Some(r) = o.downcast_ref::<ModalResponse>() {
        return match field {
            "inner" => ::std::option::Option::Some(r.inner.clone()),
            "response" => ::std::option::Option::Some(hot_val(r.response.clone())),
            "backdrop_response" => {
                ::std::option::Option::Some(hot_val(r.backdrop_response.clone()))
            }
            _ => ::std::option::Option::None,
        };
    }
    if let ::std::option::Option::Some(r) = o.downcast_ref::<ScrollAreaOutput>() {
        return match field {
            "inner" => ::std::option::Option::Some(r.inner.clone()),
            "id" => ::std::option::Option::Some(hot_val(r.id)),
            "content_size" => ::std::option::Option::Some(hot_val(r.content_size)),
            "inner_rect" => ::std::option::Option::Some(hot_val(r.inner_rect)),
            _ => ::std::option::Option::None,
        };
    }
    ::std::option::Option::None
}
