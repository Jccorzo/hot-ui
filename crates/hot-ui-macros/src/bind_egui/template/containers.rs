// Containers shown with `.show(ui, |ui| ..)`: `Frame`, `ScrollArea`, `CollapsingHeader`,
// `Grid`. Their constructors, builder methods, and `show`, which runs the interpreted closure
// against the child `Ui` egui hands it (`hot_run_ui_closure`).
//
// To add a container: as for a widget (see `widgets.rs`), with the arms here, and its kind in
// the container list of `hot_node_call` (`nodes.rs`).

/// A `ScrollArea` being built, with what egui's own type does not let the bridge read back:
/// which axes scroll, and the max sizes and scroll offsets asked for (`[x, y]`). On an axis
/// that does not scroll egui lays the content out at the offset, which overflows past
/// `f32::MAX / 32` either way, and at the max size, which overflows below `-f32::MAX / 32`
/// when the axis is the parent layout's cross axis or the parent runs backwards
/// (`bottom_up`, `right_to_left`). Both are checked at `show`, when all of that is known.
pub struct HotScrollArea {
    area: __egui::ScrollArea,
    scroll: [bool; 2],
    max: [::std::option::Option<f32>; 2],
    offset: [::std::option::Option<f32>; 2],
}

impl HotScrollArea {
    /// A scroll area that scrolls along `scroll` (`[horizontal, vertical]`).
    pub fn new(area: __egui::ScrollArea, scroll: [bool; 2]) -> Self {
        HotScrollArea {
            area,
            scroll,
            max: [::std::option::Option::None; 2],
            offset: [::std::option::Option::None; 2],
        }
    }

    /// The `ScrollArea` to show in `ui`, or why egui would panic showing it there.
    pub fn finish(self, ui: &__egui::Ui) -> ::std::result::Result<__egui::ScrollArea, ::std::string::String> {
        let layout = ui.layout();
        let horizontal = layout.main_dir().is_horizontal();
        let reversed = matches!(
            layout.main_dir(),
            __egui::Direction::RightToLeft | __egui::Direction::BottomUp
        );
        let mut area = self.area;
        for (axis, name) in [(0, "max_width"), (1, "max_height")] {
            let ::std::option::Option::Some(v) = self.max[axis] else { continue };
            let cross = (axis == 0) != horizontal;
            if !self.scroll[axis] && (cross || reversed) && v < -HOT_MAX_COORD {
                return ::std::result::Result::Err(format!(
                    "`{name}({v})` on an axis that does not scroll must be at least `-f32::MAX / 32` here: egui lays the content out at it"
                ));
            }
            area = if axis == 0 { area.max_width(v) } else { area.max_height(v) };
        }
        for (axis, name) in [(0, "horizontal_scroll_offset"), (1, "vertical_scroll_offset")] {
            let ::std::option::Option::Some(v) = self.offset[axis] else { continue };
            if !self.scroll[axis] && !(v.abs() <= HOT_MAX_COORD) {
                return ::std::result::Result::Err(format!(
                    "`{name}({v})` on an axis that does not scroll must be between `-f32::MAX / 32` and `f32::MAX / 32`: egui lays the content out at it"
                ));
            }
            area = if axis == 0 {
                area.horizontal_scroll_offset(v)
            } else {
                area.vertical_scroll_offset(v)
            };
        }
        ::std::result::Result::Ok(area)
    }
}

/// A `Grid` being built, with its `min_col_width`: egui lays a grid out right to left from
/// `-min_col_width`, so `f32::INFINITY` there is checked at `show`, against the parent `Ui`.
pub struct HotGrid {
    grid: __egui::Grid,
    min_col_width: ::std::option::Option<f32>,
}

impl HotGrid {
    /// The `Grid` to show in `ui`, or why egui would panic showing it there.
    pub fn finish(self, ui: &__egui::Ui) -> ::std::result::Result<__egui::Grid, ::std::string::String> {
        match self.min_col_width {
            ::std::option::Option::None => ::std::result::Result::Ok(self.grid),
            ::std::option::Option::Some(v)
                if v == f32::INFINITY
                    && ui.layout().main_dir() == __egui::Direction::RightToLeft =>
            {
                ::std::result::Result::Err(::std::string::String::from(
                    "`min_col_width(inf)` in a right-to-left layout: egui places the columns at minus infinity",
                ))
            }
            ::std::option::Option::Some(v) => ::std::result::Result::Ok(self.grid.min_col_width(v)),
        }
    }
}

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
            NodeKind::ScrollArea(HotScrollArea::new(__egui::ScrollArea::vertical(), [false, true]))
        }
        FnM::ScrollAreaHorizontal => {
            hot_arity(args, c, 0)?;
            NodeKind::ScrollArea(HotScrollArea::new(__egui::ScrollArea::horizontal(), [true, false]))
        }
        FnM::ScrollAreaBoth => {
            hot_arity(args, c, 0)?;
            NodeKind::ScrollArea(HotScrollArea::new(__egui::ScrollArea::both(), [true, true]))
        }
        FnM::ScrollAreaNeither => {
            hot_arity(args, c, 0)?;
            NodeKind::ScrollArea(HotScrollArea::new(__egui::ScrollArea::neither(), [false, false]))
        }
        FnM::ScrollAreaNew => {
            hot_arity(args, c, 1)?;
            {
                let b = hot_vec2b(args, c, 0)?;
                NodeKind::ScrollArea(HotScrollArea::new(__egui::ScrollArea::new(b), [b.x, b.y]))
            }
        }
        FnM::CollapsingHeaderNew => {
            hot_arity(args, c, 1)?;
            NodeKind::CollapsingHeader(__egui::CollapsingHeader::new(hot_widget_text(args, c, 0)?))
        }
        FnM::GridNew => {
            hot_arity(args, c, 1)?;
            NodeKind::Grid(HotGrid {
                grid: __egui::Grid::new(hot_salt(args, c, 0)?),
                min_col_width: ::std::option::Option::None,
            })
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
                let r = g.finish(ui)?.show(ui, |child| run(child));
                hot_opaque_val(InnerResponse::new(r.inner, r.response))
            }
            NodeKind::ScrollArea(s) if m == NodeM::Show => {
                let r = s.finish(ui)?.show(ui, |child| run(child));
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
            NodeM::Stroke => f.stroke(hot_stroke(a, c, 0, HotNum::Finite)?),
            NodeM::CornerRadius => f.corner_radius(hot_corner_radius(a, c, 0)?),
            NodeM::MultiplyWithOpacity => f.multiply_with_opacity(hot_num(a, c, 0, HotNum::Factor)?),
            _ => return ::std::result::Result::Err(unknown("Frame")),
        }),
        NodeKind::ScrollArea(mut w) => {
            w.area = match m {
                NodeM::MaxWidth => {
                    w.max[0] = ::std::option::Option::Some(hot_num(a, c, 0, HotNum::Any)?);
                    w.area
                }
                NodeM::MaxHeight => {
                    w.max[1] = ::std::option::Option::Some(hot_num(a, c, 0, HotNum::Any)?);
                    w.area
                }
                NodeM::MinScrolledWidth => w.area.min_scrolled_width(hot_num(a, c, 0, HotNum::Any)?),
                NodeM::MinScrolledHeight => w.area.min_scrolled_height(hot_num(a, c, 0, HotNum::Any)?),
                NodeM::IdSalt => w.area.id_salt(hot_salt(a, c, 0)?),
                NodeM::AutoShrink => w.area.auto_shrink(hot_vec2b(a, c, 0)?),
                NodeM::Hscroll => {
                    let b = hot_bool(a, c, 0)?;
                    w.scroll[0] = b;
                    w.area.hscroll(b)
                }
                NodeM::Vscroll => {
                    let b = hot_bool(a, c, 0)?;
                    w.scroll[1] = b;
                    w.area.vscroll(b)
                }
                NodeM::Animated => w.area.animated(hot_bool(a, c, 0)?),
                NodeM::StickToRight => w.area.stick_to_right(hot_bool(a, c, 0)?),
                NodeM::StickToBottom => w.area.stick_to_bottom(hot_bool(a, c, 0)?),
                NodeM::HorizontalScrollOffset => {
                    w.offset[0] = ::std::option::Option::Some(hot_num(a, c, 0, HotNum::NotNan)?);
                    w.area
                }
                NodeM::VerticalScrollOffset => {
                    w.offset[1] = ::std::option::Option::Some(hot_num(a, c, 0, HotNum::NotNan)?);
                    w.area
                }
                _ => return ::std::result::Result::Err(unknown("ScrollArea")),
            };
            NodeKind::ScrollArea(w)
        }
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
        NodeKind::Grid(mut w) => {
            w.grid = match m {
                NodeM::NumColumns => w.grid.num_columns(hot_usize(a, c, 0)?),
                NodeM::Striped => w.grid.striped(hot_bool(a, c, 0)?),
                NodeM::MinColWidth => {
                    w.min_col_width =
                        ::std::option::Option::Some(hot_num(a, c, 0, HotNum::NotNan)?);
                    w.grid
                }
                NodeM::MinRowHeight => w.grid.min_row_height(hot_f32_any(a, c, 0)?),
                NodeM::MaxColWidth => w.grid.max_col_width(hot_f32_any(a, c, 0)?),
                NodeM::Spacing => w.grid.spacing(hot_vec2_any(a, c, 0)?),
                NodeM::StartRow => w.grid.start_row(hot_grid_row(a, c, 0)?),
                _ => return ::std::result::Result::Err(unknown("Grid")),
            };
            NodeKind::Grid(w)
        }
        other => return ::std::result::Result::Err(unknown(other.type_name())),
    };
    ::std::result::Result::Ok(NodeOut::Node(next))
}
