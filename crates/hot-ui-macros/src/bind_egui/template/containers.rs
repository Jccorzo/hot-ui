// Containers shown with `.show(ui, |ui| ..)`: `Frame`, `ScrollArea`, `CollapsingHeader`,
// `Grid`. Their constructors, builder methods, and `show`, which runs the interpreted closure
// against the child `Ui` egui hands it (`hot_run_ui_closure`).
//
// To add a container: as for a widget (see `widgets.rs`), with the arms here, and its kind in
// the container list of `hot_node_call` (`nodes.rs`).

/// A `ScrollArea` being built, with what egui's own type does not let the bridge read back:
/// which axes scroll, and the max sizes asked for (`[x, y]`). On an axis that does not scroll
/// egui lays the content out at the max size, which overflows below `-f32::MAX / 32` when the
/// axis is the parent layout's cross axis or the parent runs backwards (`bottom_up`,
/// `right_to_left`); that is checked at `show`, when all of it is known.
pub struct HotScrollArea {
    area: __egui::ScrollArea,
    scroll: [bool; 2],
    max: [::std::option::Option<f32>; 2],
}

impl HotScrollArea {
    /// A scroll area that scrolls along `scroll` (`[horizontal, vertical]`).
    pub fn new(area: __egui::ScrollArea, scroll: [bool; 2]) -> Self {
        HotScrollArea {
            area,
            scroll,
            max: [::std::option::Option::None; 2],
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
        ::std::result::Result::Ok(area)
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
            NodeKind::Grid(__egui::Grid::new(hot_salt(args, c, 0)?))
        }
        _ => return ::std::result::Result::Ok(::std::option::Option::None),
    };
    ::std::result::Result::Ok(::std::option::Option::Some(EguiNode::new(kind)))
}

::std::thread_local! {
    static HOT_GRID_UIS: ::std::cell::RefCell<::std::vec::Vec<usize>> =
        const { ::std::cell::RefCell::new(::std::vec::Vec::new()) };
}

/// The `Ui` of a `Grid` the bridge shows, known by its address while the grid's closure runs:
/// egui asserts that `add_space` is not called on it, and does not say which `Ui` is a grid.
pub struct HotGridUi;

impl HotGridUi {
    /// Marks `ui` as a grid's `Ui` until the guard is dropped.
    pub fn enter(ui: &__egui::Ui) -> HotGridUi {
        let at = ui as *const __egui::Ui as usize;
        HOT_GRID_UIS.with(|g| g.borrow_mut().push(at));
        HotGridUi
    }

    /// Whether `ui` is the `Ui` of a grid the bridge is showing.
    pub fn is_grid(ui: &__egui::Ui) -> bool {
        let at = ui as *const __egui::Ui as usize;
        HOT_GRID_UIS.with(|g| g.borrow().last() == ::std::option::Option::Some(&at))
    }
}

impl ::std::ops::Drop for HotGridUi {
    fn drop(&mut self) {
        HOT_GRID_UIS.with(|g| {
            g.borrow_mut().pop();
        });
    }
}

/// `scroll_area.show_rows(ui, row_height, total_rows, |ui, rows| ..)`, its row height and
/// count read: the closure gets the range of rows in view. All the rows must fit in the layout
/// guard's range.
fn hot_show_rows(
    s: HotScrollArea,
    row_height: f32,
    total_rows: usize,
    a: &hot_ui::Args<'_, EguiBackend>,
    c: &str,
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<NodeOut, ::std::string::String> {
    let closure = hot_closure(a, c, 3)?;
    let (ui, backend, cx) = hot_split_ctx(ctx, c)?;
    let height = (row_height + ui.spacing().item_spacing.y) * total_rows as f32;
    if !(height <= HOT_MAX_LAYOUT) {
        return ::std::result::Result::Err(format!(
            "`show_rows`: {total_rows} rows of {row_height} points make the content {height} points tall; the bridge keeps a `Ui` within {HOT_MAX_LAYOUT:.0} points, where egui's layout and text stay safe"
        ));
    }
    let area = s.finish(ui)?;
    let mut err = ::std::option::Option::None;
    let r = area.show_rows(ui, row_height, total_rows, |child, rows| {
        let range = hot_ui::HotVal::range(
            hot_ui::HotVal::Int(rows.start as i64),
            hot_ui::HotVal::Int(rows.end as i64),
            false,
        );
        hot_run_ui_closure_with(backend, &closure, child, vec![hot_ui::RtVal::Data(range)], cx, &mut err)
    });
    hot_after_closure(
        NodeOut::Value(hot_opaque_val(ScrollAreaOutput {
            inner: r.inner,
            id: r.id,
            content_size: r.content_size,
            inner_rect: r.inner_rect,
        })),
        err,
    )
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
    let kind = match (kind, m) {
        (NodeKind::ScrollArea(s), NodeM::ShowRows) => {
            hot_arity(a, c, 4)?;
            hot_expect_ui(a, c, 0)?;
            let row_height = hot_num(a, c, 1, HotNum::Size)?;
            let total_rows = hot_usize(a, c, 2)?;
            return hot_show_rows(s, row_height, total_rows, a, c, ctx);
        }
        (k, _) => k,
    };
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
                if ui.layout().main_dir() == __egui::Direction::RightToLeft {
                    return ::std::result::Result::Err(::std::string::String::from(
                        "`Grid::show` in a right-to-left layout: egui does not lay grids out right to left (it stretches the grid to minus infinity, and a second one panics); show it in `ui.vertical(|ui| ..)` or a left-to-right layout",
                    ));
                }
                let r = g.show(ui, |child| {
                    let _cell = HotGridUi::enter(child);
                    run(child)
                });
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
            NodeM::Stroke => f.stroke(hot_stroke(a, c, 0, HotNum::Space)?),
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
                    w.area.horizontal_scroll_offset(hot_num(a, c, 0, HotNum::Offset)?)
                }
                NodeM::VerticalScrollOffset => {
                    w.area.vertical_scroll_offset(hot_num(a, c, 0, HotNum::Offset)?)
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
        NodeKind::Grid(g) => NodeKind::Grid(match m {
            NodeM::NumColumns => g.num_columns(hot_usize(a, c, 0)?),
            NodeM::Striped => g.striped(hot_bool(a, c, 0)?),
            NodeM::MinColWidth => g.min_col_width(hot_num(a, c, 0, HotNum::Space)?),
            NodeM::MinRowHeight => g.min_row_height(hot_num(a, c, 0, HotNum::Step)?),
            NodeM::MaxColWidth => g.max_col_width(hot_f32_any(a, c, 0)?),
            // Any: egui keeps half of it on each side of a cell as an `i8`, which saturates.
            NodeM::Spacing => g.spacing(hot_vec2_any(a, c, 0)?),
            NodeM::StartRow => g.start_row(hot_grid_row(a, c, 0)?),
            _ => return ::std::result::Result::Err(unknown("Grid")),
        }),
        other => return ::std::result::Result::Err(unknown(other.type_name())),
    };
    ::std::result::Result::Ok(NodeOut::Node(next))
}
