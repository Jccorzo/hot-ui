// Containers shown with `.show(ui, |ui| ..)`: `Frame`, `ScrollArea`, `CollapsingHeader`,
// `Grid`. Their constructors, builder methods, and `show`, which runs the interpreted closure
// against the child `Ui` egui hands it (`hot_run_ui_closure`).
//
// To add a container: as for a widget (see `widgets.rs`), with the arms here, and its kind in
// the container list of `hot_node_call` (`nodes.rs`).

/// Constructs a container node for function `f`; `Ok(None)` when `f` is not one.
pub fn hot_container_ctor<S: ArgSource + ?Sized>(
    f: FnM,
    args: &S,
) -> ::std::result::Result<::std::option::Option<EguiNode>, ::std::string::String> {
    let c = f.name();
    let style = |args: &S| -> ::std::result::Result<
        ::std::sync::Arc<__egui::Style>,
        ::std::string::String,
    > {
        hot_arity(args, c, 1)?;
        hot_opaque::<S, ::std::sync::Arc<__egui::Style>>(args, c, 0, "a Style (`ui.style()`)")
    };
    let kind = match f {
        FnM::FrameNew | FnM::FrameDefault => {
            hot_arity(args, c, 0)?;
            NodeKind::Frame(__egui::Frame::new())
        }
        FnM::FrameGroup => NodeKind::Frame(__egui::Frame::group(style(args)?.as_ref())),
        FnM::FrameCanvas => NodeKind::Frame(__egui::Frame::canvas(style(args)?.as_ref())),
        FnM::FrameDarkCanvas => NodeKind::Frame(__egui::Frame::dark_canvas(style(args)?.as_ref())),
        FnM::FrameWindow => NodeKind::Frame(__egui::Frame::window(style(args)?.as_ref())),
        FnM::FrameMenu => NodeKind::Frame(__egui::Frame::menu(style(args)?.as_ref())),
        FnM::FramePopup => NodeKind::Frame(__egui::Frame::popup(style(args)?.as_ref())),
        FnM::FrameCentralPanel => {
            NodeKind::Frame(__egui::Frame::central_panel(style(args)?.as_ref()))
        }
        FnM::FrameSideTopPanel => {
            NodeKind::Frame(__egui::Frame::side_top_panel(style(args)?.as_ref()))
        }
        FnM::ScrollAreaVertical => {
            hot_arity(args, c, 0)?;
            NodeKind::ScrollArea(__egui::ScrollArea::vertical())
        }
        FnM::ScrollAreaHorizontal => {
            hot_arity(args, c, 0)?;
            NodeKind::ScrollArea(__egui::ScrollArea::horizontal())
        }
        FnM::ScrollAreaBoth => {
            hot_arity(args, c, 0)?;
            NodeKind::ScrollArea(__egui::ScrollArea::both())
        }
        FnM::ScrollAreaNeither => {
            hot_arity(args, c, 0)?;
            NodeKind::ScrollArea(__egui::ScrollArea::neither())
        }
        FnM::ScrollAreaNew => {
            hot_arity(args, c, 1)?;
            NodeKind::ScrollArea(__egui::ScrollArea::new(hot_vec2b(args, c, 0)?))
        }
        FnM::CollapsingHeaderNew => {
            hot_arity(args, c, 1)?;
            NodeKind::CollapsingHeader(__egui::CollapsingHeader::new(hot_widget_text(args, c, 0)?))
        }
        FnM::GridNew => {
            hot_arity(args, c, 1)?;
            NodeKind::Grid(__egui::Grid::new(hot_salt(args, c, 0)?))
        }
        _ => return ::std::result::Result::Ok(::std::option::Option::None),
    };
    ::std::result::Result::Ok(::std::option::Option::Some(EguiNode::new(kind)))
}

/// Applies builder method `m` (named `method`) to the container `kind`, or shows it.
pub fn hot_container_call(
    kind: NodeKind,
    m: NodeM,
    method: &str,
    args: &mut hot_ui::Args<'_, EguiBackend>,
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<NodeOut, ::std::string::String> {
    let a = &*args;
    let c = method;
    if matches!(m, NodeM::Show | NodeM::ShowUnindented) {
        hot_arity(a, c, 2)?;
        hot_expect_ui(a, c, 0)?;
        let closure = hot_closure(a, c, 1)?;
        let (ui, backend, cx) = hot_split_ctx(ctx, c)?;
        let mut err = ::std::option::Option::None;
        let mut run =
            |child: &mut __egui::Ui| hot_run_ui_closure(backend, &closure, child, cx, &mut err);
        let out = match kind {
            NodeKind::Frame(f) if m == NodeM::Show => {
                let r = f.show(ui, |child| run(child));
                hot_opaque_val(InnerResponse::new(r.inner, r.response))
            }
            NodeKind::Grid(g) if m == NodeM::Show => {
                let r = g.show(ui, |child| run(child));
                hot_opaque_val(InnerResponse::new(r.inner, r.response))
            }
            NodeKind::ScrollArea(s) if m == NodeM::Show => {
                let r = s.show(ui, |child| run(child));
                hot_opaque_val(ScrollAreaOutput {
                    inner: r.inner,
                    id: r.id,
                    content_size: r.content_size,
                    inner_rect: r.inner_rect,
                })
            }
            NodeKind::CollapsingHeader(h) => {
                let r = if m == NodeM::Show {
                    h.show(ui, |child| run(child))
                } else {
                    h.show_unindented(ui, |child| run(child))
                };
                hot_opaque_val(CollapsingResponse::from_egui(r))
            }
            other => {
                return ::std::result::Result::Err(hot_unknown_node_method(
                    method,
                    other.type_name(),
                ))
            }
        };
        return hot_after_closure(NodeOut::Value(out), err);
    }
    let unknown = |ty: &str| hot_unknown_node_method(method, ty);
    let next = match kind {
        NodeKind::Frame(f) => NodeKind::Frame(match m {
            NodeM::InnerMargin => f.inner_margin(hot_margin(a, c, 0)?),
            NodeM::OuterMargin => f.outer_margin(hot_margin(a, c, 0)?),
            NodeM::Fill => f.fill(hot_color(a, c, 0)?),
            NodeM::Stroke => f.stroke(hot_stroke(a, c, 0)?),
            NodeM::CornerRadius => f.corner_radius(hot_corner_radius(a, c, 0)?),
            NodeM::MultiplyWithOpacity => f.multiply_with_opacity(hot_unit(a, c, 0)?),
            _ => return ::std::result::Result::Err(unknown("Frame")),
        }),
        NodeKind::ScrollArea(s) => NodeKind::ScrollArea(match m {
            NodeM::MaxWidth => s.max_width(hot_extent_or_inf(a, c, 0)?),
            NodeM::MaxHeight => s.max_height(hot_extent_or_inf(a, c, 0)?),
            NodeM::MinScrolledWidth => s.min_scrolled_width(hot_extent(a, c, 0)?),
            NodeM::MinScrolledHeight => s.min_scrolled_height(hot_extent(a, c, 0)?),
            NodeM::IdSalt => s.id_salt(hot_salt(a, c, 0)?),
            NodeM::AutoShrink => s.auto_shrink(hot_vec2b(a, c, 0)?),
            NodeM::Hscroll => s.hscroll(hot_bool(a, c, 0)?),
            NodeM::Vscroll => s.vscroll(hot_bool(a, c, 0)?),
            NodeM::Animated => s.animated(hot_bool(a, c, 0)?),
            NodeM::StickToRight => s.stick_to_right(hot_bool(a, c, 0)?),
            NodeM::StickToBottom => s.stick_to_bottom(hot_bool(a, c, 0)?),
            NodeM::VerticalScrollOffset => s.vertical_scroll_offset(hot_f32(a, c, 0)?),
            NodeM::HorizontalScrollOffset => s.horizontal_scroll_offset(hot_f32(a, c, 0)?),
            _ => return ::std::result::Result::Err(unknown("ScrollArea")),
        }),
        NodeKind::CollapsingHeader(h) => NodeKind::CollapsingHeader(match m {
            NodeM::DefaultOpen => h.default_open(hot_bool(a, c, 0)?),
            NodeM::Open => h.open(hot_arg(a, c, 0, "an Option<bool>", |v| match v {
                hot_ui::HotVal::Opt(o) => match o {
                    ::std::option::Option::None => {
                        ::std::option::Option::Some(::std::option::Option::None)
                    }
                    ::std::option::Option::Some(b) => b.as_bool().map(::std::option::Option::Some),
                },
                _ => ::std::option::Option::None,
            })?),
            NodeM::IdSalt => h.id_salt(hot_salt(a, c, 0)?),
            NodeM::Enabled => h.enabled(hot_bool(a, c, 0)?),
            NodeM::ShowBackground => h.show_background(hot_bool(a, c, 0)?),
            NodeM::WrapMode => h.wrap_mode(hot_enum(a, c, 0, "TextWrapMode")?),
            _ => return ::std::result::Result::Err(unknown("CollapsingHeader")),
        }),
        NodeKind::Grid(g) => NodeKind::Grid(match m {
            NodeM::NumColumns => g.num_columns(hot_grid_index(a, c, 0)?),
            NodeM::Striped => g.striped(hot_bool(a, c, 0)?),
            NodeM::MinColWidth => g.min_col_width(hot_extent(a, c, 0)?),
            NodeM::MinRowHeight => g.min_row_height(hot_extent(a, c, 0)?),
            NodeM::MaxColWidth => g.max_col_width(hot_extent_or_inf(a, c, 0)?),
            NodeM::Spacing => g.spacing(hot_size2(a, c, 0)?),
            NodeM::StartRow => g.start_row(hot_grid_index(a, c, 0)?),
            _ => return ::std::result::Result::Err(unknown("Grid")),
        }),
        other => return ::std::result::Result::Err(unknown(other.type_name())),
    };
    ::std::result::Result::Ok(NodeOut::Node(next))
}
