// Methods of `ui` (`egui::Ui`): text, buttons, layout, `add`, sizes, and the methods that take
// a `|ui| ..` closure (`horizontal`, `group`, `collapsing`, ...), which run it against the child
// `Ui` through `hot_run_ui_closure`.
//
// To add a method: a `UiM` variant (`names.rs`) and an arm here (in `hot_ui_with_closure` when
// it takes a closure).

/// Calls `ui` method `m` with `args`.
pub fn hot_ui_method(
    m: UiM,
    args: ::std::vec::Vec<hot_ui::RtVal<EguiBackend>>,
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<hot_ui::RtVal<EguiBackend>, ::std::string::String> {
    hot_guarded(ctx, m.name(), |ctx| hot_ui_method_unguarded(m, args, ctx))
}

fn hot_ui_method_unguarded(
    m: UiM,
    mut args: ::std::vec::Vec<hot_ui::RtVal<EguiBackend>>,
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<hot_ui::RtVal<EguiBackend>, ::std::string::String> {
    let c = m.name();
    if let ::std::option::Option::Some(out) = hot_ui_with_closure(m, &args, ctx)? {
        return ::std::result::Result::Ok(out);
    }
    let (ui, _, _) = hot_split_ctx(ctx, c)?;
    let a: &[hot_ui::RtVal<EguiBackend>] = &args;
    if let ::std::option::Option::Some(r) = hot_ui_place_method(m, a, ui)? {
        return ::std::result::Result::Ok(hot_opaque_val(r));
    }
    let n = |k: usize| hot_arity(a, c, k);
    let resp = |r: __egui::Response| ::std::result::Result::Ok(hot_opaque_val(r));
    let unit = || ::std::result::Result::Ok(hot_data(hot_ui::HotVal::Unit));
    let float = |f: f32| ::std::result::Result::Ok(hot_data(hot_ui::HotVal::Float(f64::from(f))));
    let flag = |b: bool| ::std::result::Result::Ok(hot_data(hot_ui::HotVal::Bool(b)));
    match m {
        UiM::Label => {
            n(1)?;
            resp(ui.label(hot_widget_text(a, c, 0)?))
        }
        UiM::Heading => {
            n(1)?;
            resp(ui.heading(hot_rich_text(a, c, 0)?))
        }
        UiM::Strong => {
            n(1)?;
            resp(ui.strong(hot_rich_text(a, c, 0)?))
        }
        UiM::Weak => {
            n(1)?;
            resp(ui.weak(hot_rich_text(a, c, 0)?))
        }
        UiM::Small => {
            n(1)?;
            resp(ui.small(hot_rich_text(a, c, 0)?))
        }
        UiM::Monospace => {
            n(1)?;
            resp(ui.monospace(hot_rich_text(a, c, 0)?))
        }
        UiM::Code => {
            n(1)?;
            resp(ui.code(hot_rich_text(a, c, 0)?))
        }
        UiM::ColoredLabel => {
            n(2)?;
            resp(ui.colored_label(hot_color(a, c, 0)?, hot_rich_text(a, c, 1)?))
        }
        UiM::Hyperlink => {
            n(1)?;
            resp(ui.hyperlink(hot_string(a, c, 0)?))
        }
        UiM::HyperlinkTo => {
            n(2)?;
            resp(ui.hyperlink_to(hot_widget_text(a, c, 0)?, hot_string(a, c, 1)?))
        }
        UiM::Link => {
            n(1)?;
            resp(ui.link(hot_widget_text(a, c, 0)?))
        }
        UiM::Button => {
            n(1)?;
            resp(ui.button(hot_widget_text(a, c, 0)?))
        }
        UiM::SmallButton => {
            n(1)?;
            resp(ui.small_button(hot_widget_text(a, c, 0)?))
        }
        UiM::SelectableLabel => {
            n(2)?;
            resp(ui.selectable_label(hot_bool(a, c, 0)?, hot_widget_text(a, c, 1)?))
        }
        UiM::Radio => {
            n(2)?;
            resp(ui.radio(hot_bool(a, c, 0)?, hot_widget_text(a, c, 1)?))
        }
        UiM::Separator => {
            n(0)?;
            resp(ui.separator())
        }
        UiM::Spinner => {
            n(0)?;
            resp(ui.spinner())
        }
        UiM::AddSpace => {
            n(1)?;
            let amount = hot_num(a, c, 0, HotNum::Space)?;
            if HotGridUi::is_grid(ui) {
                return ::std::result::Result::Err(::std::string::String::from(
                    "`add_space` in a `Grid`'s own `ui`: egui asserts against it (a grid places its cells itself; put the space in a cell, `ui.vertical(|ui| ui.add_space(..))`)",
                ));
            }
            ui.add_space(amount);
            unit()
        }
        UiM::EndRow => {
            n(0)?;
            ui.end_row();
            unit()
        }
        UiM::SetRowHeight => {
            n(1)?;
            ui.set_row_height(hot_num(a, c, 0, HotNum::Step)?);
            unit()
        }
        UiM::Add => {
            n(1)?;
            let w = hot_take_widget(&mut args, c, 0)?;
            resp(hot_widget_show(w, ui, HotAdd::Add, c)?)
        }
        UiM::AddSized => {
            n(2)?;
            let size = hot_num2(a, c, 0, HotNum::Size)?;
            let w = hot_take_widget(&mut args, c, 1)?;
            resp(hot_widget_show(w, ui, HotAdd::Sized(size), c)?)
        }
        UiM::AddEnabled => {
            n(2)?;
            let on = hot_bool(a, c, 0)?;
            let w = hot_take_widget(&mut args, c, 1)?;
            resp(hot_widget_show(w, ui, HotAdd::Enabled(on), c)?)
        }
        UiM::AddVisible => {
            n(2)?;
            let on = hot_bool(a, c, 0)?;
            let w = hot_take_widget(&mut args, c, 1)?;
            resp(hot_widget_show(w, ui, HotAdd::Visible(on), c)?)
        }
        UiM::SetMinWidth => {
            n(1)?;
            ui.set_min_width(hot_num(a, c, 0, HotNum::Size)?);
            unit()
        }
        UiM::SetMaxWidth => {
            n(1)?;
            ui.set_max_width(hot_no_limit(hot_num(a, c, 0, HotNum::Max)?));
            unit()
        }
        UiM::SetWidth => {
            n(1)?;
            ui.set_width(hot_num(a, c, 0, HotNum::Size)?);
            unit()
        }
        UiM::SetMinHeight => {
            n(1)?;
            ui.set_min_height(hot_num(a, c, 0, HotNum::Size)?);
            unit()
        }
        UiM::SetMaxHeight => {
            n(1)?;
            ui.set_max_height(hot_no_limit(hot_num(a, c, 0, HotNum::Max)?));
            unit()
        }
        UiM::SetHeight => {
            n(1)?;
            ui.set_height(hot_num(a, c, 0, HotNum::Size)?);
            unit()
        }
        UiM::SetMinSize => {
            n(1)?;
            ui.set_min_size(hot_num2(a, c, 0, HotNum::Size)?);
            unit()
        }
        UiM::SetMaxSize => {
            n(1)?;
            let max = hot_num2(a, c, 0, HotNum::Max)?;
            ui.set_max_size(__egui::vec2(hot_no_limit(max.x), hot_no_limit(max.y)));
            unit()
        }
        UiM::TakeAvailableWidth => {
            n(0)?;
            ui.take_available_width();
            unit()
        }
        UiM::TakeAvailableHeight => {
            n(0)?;
            ui.take_available_height();
            unit()
        }
        UiM::TakeAvailableSpace => {
            n(0)?;
            ui.take_available_space();
            unit()
        }
        UiM::ShrinkWidthToCurrent => {
            n(0)?;
            ui.shrink_width_to_current();
            unit()
        }
        UiM::ShrinkHeightToCurrent => {
            n(0)?;
            ui.shrink_height_to_current();
            unit()
        }
        UiM::Disable => {
            n(0)?;
            ui.disable();
            unit()
        }
        UiM::SetInvisible => {
            n(0)?;
            ui.set_invisible();
            unit()
        }
        UiM::SetOpacity => {
            n(1)?;
            ui.set_opacity(hot_f32_any(a, c, 0)?);
            unit()
        }
        UiM::MultiplyOpacity => {
            n(1)?;
            ui.multiply_opacity(hot_f32_any(a, c, 0)?);
            unit()
        }
        UiM::Opacity => {
            n(0)?;
            float(ui.opacity())
        }
        UiM::IsEnabled => {
            n(0)?;
            flag(ui.is_enabled())
        }
        UiM::IsVisible => {
            n(0)?;
            flag(ui.is_visible())
        }
        UiM::IsSizingPass => {
            n(0)?;
            flag(ui.is_sizing_pass())
        }
        UiM::AvailableWidth => {
            n(0)?;
            float(ui.available_width())
        }
        UiM::AvailableHeight => {
            n(0)?;
            float(ui.available_height())
        }
        UiM::AvailableSize => {
            n(0)?;
            ::std::result::Result::Ok(hot_opaque_val(ui.available_size()))
        }
        UiM::AvailableSizeBeforeWrap => {
            n(0)?;
            ::std::result::Result::Ok(hot_opaque_val(ui.available_size_before_wrap()))
        }
        UiM::MinRect => {
            n(0)?;
            ::std::result::Result::Ok(hot_opaque_val(ui.min_rect()))
        }
        UiM::MaxRect => {
            n(0)?;
            ::std::result::Result::Ok(hot_opaque_val(ui.max_rect()))
        }
        UiM::MinSize => {
            n(0)?;
            ::std::result::Result::Ok(hot_opaque_val(ui.min_size()))
        }
        UiM::PixelsPerPoint => {
            n(0)?;
            float(ui.pixels_per_point())
        }
        UiM::Ctx => {
            n(0)?;
            ::std::result::Result::Ok(hot_opaque_val(ui.ctx().clone()))
        }
        UiM::Visuals => {
            n(0)?;
            ::std::result::Result::Ok(hot_opaque_val(ui.visuals().clone()))
        }
        UiM::Style => {
            n(0)?;
            ::std::result::Result::Ok(hot_opaque_val(ui.style().clone()))
        }
        UiM::Id | UiM::ScopeId => {
            n(0)?;
            ::std::result::Result::Ok(hot_opaque_val(ui.scope_id()))
        }
        UiM::MakePersistentId => {
            n(1)?;
            ::std::result::Result::Ok(hot_opaque_val(ui.make_persistent_id(hot_salt(a, c, 0)?)))
        }
        UiM::AllocateSpace => {
            n(1)?;
            let (id, rect) = ui.allocate_space(hot_num2(a, c, 0, HotNum::Size)?);
            ::std::result::Result::Ok(hot_data(hot_ui::HotVal::tuple(vec![
                hot_val(id),
                hot_val(rect),
            ])))
        }
        UiM::AllocateExactSize => {
            n(2)?;
            let (rect, r) =
                ui.allocate_exact_size(hot_num2(a, c, 0, HotNum::Size)?, hot_opaque(a, c, 1, "a Sense")?);
            ::std::result::Result::Ok(hot_data(hot_ui::HotVal::tuple(vec![
                hot_val(rect),
                hot_val(r),
            ])))
        }
        UiM::AllocateResponse => {
            n(2)?;
            resp(ui.allocate_response(hot_num2(a, c, 0, HotNum::Size)?, hot_opaque(a, c, 1, "a Sense")?))
        }
        UiM::TextStyleHeight => {
            n(1)?;
            let style: __egui::TextStyle = hot_enum(a, c, 0, "TextStyle")?;
            float(ui.text_style_height(&style))
        }
        UiM::Close => {
            n(0)?;
            ui.close();
            unit()
        }
        // The methods that write through `&mut` were answered above (`places.rs`).
        UiM::Checkbox
        | UiM::ToggleValue
        | UiM::RadioValue
        | UiM::SelectableValue
        | UiM::TextEditSingleline
        | UiM::TextEditMultiline
        | UiM::CodeEditor
        | UiM::DragAngle
        | UiM::DragAngleTau
        | UiM::ColorEditButtonSrgba
        | UiM::ColorEditButtonSrgb
        | UiM::ColorEditButtonRgb
        | UiM::ColorEditButtonSrgbaPremultiplied
        | UiM::ColorEditButtonSrgbaUnmultiplied
        | UiM::ColorEditButtonRgbaPremultiplied
        | UiM::ColorEditButtonRgbaUnmultiplied => {
            ::std::unreachable!("answered by `hot_ui_place_method`")
        }
        // The closure-taking methods were answered above.
        UiM::Horizontal
        | UiM::HorizontalWrapped
        | UiM::HorizontalCentered
        | UiM::HorizontalTop
        | UiM::Vertical
        | UiM::VerticalCentered
        | UiM::VerticalCenteredJustified
        | UiM::CenteredAndJustified
        | UiM::Group
        | UiM::Scope
        | UiM::Indent
        | UiM::Collapsing
        | UiM::WithLayout
        | UiM::PushId
        | UiM::AddEnabledUi
        | UiM::MenuButton => ::std::unreachable!("answered by hot_ui_with_closure"),
    }
}

/// The `ui` methods that take a `|ui| ..` closure as their last argument; `Ok(None)` for the
/// others. The closure runs against the child `Ui` egui hands the Rust closure.
pub fn hot_ui_with_closure(
    m: UiM,
    args: &[hot_ui::RtVal<EguiBackend>],
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<EguiBackend>>, ::std::string::String>
{
    let c = m.name();
    // Arguments before the closure.
    let lead = match m {
        UiM::Horizontal
        | UiM::HorizontalWrapped
        | UiM::HorizontalCentered
        | UiM::HorizontalTop
        | UiM::Vertical
        | UiM::VerticalCentered
        | UiM::VerticalCenteredJustified
        | UiM::CenteredAndJustified
        | UiM::Group
        | UiM::Scope => 0,
        UiM::Indent
        | UiM::Collapsing
        | UiM::WithLayout
        | UiM::PushId
        | UiM::AddEnabledUi
        | UiM::MenuButton => 1,
        _ => return ::std::result::Result::Ok(::std::option::Option::None),
    };
    hot_arity(args, c, lead + 1)?;
    let closure = hot_closure(args, c, lead)?;
    let (ui, backend, cx) = hot_split_ctx(ctx, c)?;
    let mut err = ::std::option::Option::None;
    let mut run =
        |child: &mut __egui::Ui| hot_run_ui_closure(backend, &closure, child, cx, &mut err);
    let inner = |r: __egui::InnerResponse<hot_ui::HotVal>| {
        hot_opaque_val(InnerResponse::new(r.inner, r.response))
    };
    let out = match m {
        UiM::Horizontal => inner(ui.horizontal(|u| run(u))),
        UiM::HorizontalWrapped => inner(ui.horizontal_wrapped(|u| run(u))),
        UiM::HorizontalCentered => inner(ui.horizontal_centered(|u| run(u))),
        UiM::HorizontalTop => inner(ui.horizontal_top(|u| run(u))),
        UiM::Vertical => inner(ui.vertical(|u| run(u))),
        UiM::VerticalCentered => inner(ui.vertical_centered(|u| run(u))),
        UiM::VerticalCenteredJustified => inner(ui.vertical_centered_justified(|u| run(u))),
        UiM::CenteredAndJustified => inner(ui.centered_and_justified(|u| run(u))),
        UiM::Group => inner(ui.group(|u| run(u))),
        UiM::Scope => inner(ui.scope(|u| run(u))),
        UiM::Indent => {
            let salt = hot_salt(args, c, 0)?;
            if !ui.layout().is_vertical() {
                return ::std::result::Result::Err(::std::string::String::from(
                    "`indent` in a horizontal layout: egui asserts that only a vertical layout is indented (indent inside `ui.vertical(|ui| ..)`)",
                ));
            }
            inner(ui.indent(salt, |u| run(u)))
        }
        UiM::PushId => inner(ui.push_id(hot_salt(args, c, 0)?, |u| run(u))),
        UiM::WithLayout => inner(ui.with_layout(hot_opaque(args, c, 0, "a Layout")?, |u| run(u))),
        UiM::AddEnabledUi => inner(ui.add_enabled_ui(hot_bool(args, c, 0)?, |u| run(u))),
        UiM::Collapsing => hot_opaque_val(CollapsingResponse::from_egui(
            ui.collapsing(hot_widget_text(args, c, 0)?, |u| run(u)),
        )),
        UiM::MenuButton => {
            let r = ui.menu_button(hot_widget_text(args, c, 0)?, |u| run(u));
            let v = match r.inner {
                ::std::option::Option::Some(v) => hot_ui::HotVal::some(v),
                ::std::option::Option::None => hot_ui::HotVal::none(),
            };
            hot_opaque_val(InnerResponse::new(v, r.response))
        }
        _ => ::std::unreachable!("filtered above"),
    };
    hot_after_closure(::std::option::Option::Some(out), err)
}
