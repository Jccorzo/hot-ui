// Widgets: their constructors (`Button::new`), their builder methods, and showing them
// (`ui.add(w)`, `w.ui(ui)`, `ui.add_sized(..)`, ...).
//
// To add a widget: a `NodeKind` variant (`nodes.rs`), its constructor names in `FnM` and its
// method names in `NodeM` (`names.rs`), then a constructor arm in `hot_widget_ctor`, a method
// arm in `hot_widget_call` and a show arm in `hot_widget_show`.

/// Constructs a widget node for function `f`; `Ok(None)` when `f` is not a widget constructor.
pub fn hot_widget_ctor<S: ArgSource + ?Sized>(
    f: FnM,
    args: &S,
) -> ::std::result::Result<::std::option::Option<EguiNode>, ::std::string::String> {
    let c = f.name();
    let kind = match f {
        FnM::ButtonNew => {
            hot_arity(args, c, 1)?;
            NodeKind::Button(__egui::Button::new(hot_widget_text(args, c, 0)?))
        }
        FnM::ButtonSelectable => {
            hot_arity(args, c, 2)?;
            NodeKind::Button(__egui::Button::selectable(
                hot_bool(args, c, 0)?,
                hot_widget_text(args, c, 1)?,
            ))
        }
        FnM::LabelNew => {
            hot_arity(args, c, 1)?;
            NodeKind::Label(__egui::Label::new(hot_widget_text(args, c, 0)?))
        }
        FnM::SeparatorDefault => {
            hot_arity(args, c, 0)?;
            NodeKind::Separator(__egui::Separator::default())
        }
        FnM::SpinnerNew | FnM::SpinnerDefault => {
            hot_arity(args, c, 0)?;
            NodeKind::Spinner(__egui::Spinner::new())
        }
        FnM::ProgressBarNew => {
            hot_arity(args, c, 1)?;
            NodeKind::ProgressBar(__egui::ProgressBar::new(hot_f32_any(args, c, 0)?))
        }
        FnM::HyperlinkNew => {
            hot_arity(args, c, 1)?;
            NodeKind::Hyperlink(__egui::Hyperlink::new(hot_string(args, c, 0)?))
        }
        FnM::HyperlinkFromLabelAndUrl => {
            hot_arity(args, c, 2)?;
            NodeKind::Hyperlink(__egui::Hyperlink::from_label_and_url(
                hot_widget_text(args, c, 0)?,
                hot_string(args, c, 1)?,
            ))
        }
        FnM::LinkNew => {
            hot_arity(args, c, 1)?;
            NodeKind::Link(__egui::Link::new(hot_widget_text(args, c, 0)?))
        }
        FnM::RadioButtonNew => {
            hot_arity(args, c, 2)?;
            NodeKind::RadioButton(__egui::RadioButton::new(
                hot_bool(args, c, 0)?,
                hot_widget_text(args, c, 1)?,
            ))
        }
        _ => return ::std::result::Result::Ok(::std::option::Option::None),
    };
    ::std::result::Result::Ok(::std::option::Option::Some(EguiNode::new(kind)))
}

/// Applies builder method `m` (named `method`) to the widget `kind`, or shows it (`.ui(ui)`).
pub fn hot_widget_call(
    kind: NodeKind,
    m: NodeM,
    method: &str,
    args: &mut hot_ui::Args<'_, EguiBackend>,
    ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<NodeOut, ::std::string::String> {
    let a = &*args;
    let c = method;
    if m == NodeM::Ui {
        hot_arity(a, c, 1)?;
        hot_expect_ui(a, c, 0)?;
        let (ui, _, _) = hot_split_ctx(ctx, c)?;
        let r = hot_widget_show(kind, ui, HotAdd::Ui, c)?;
        return ::std::result::Result::Ok(NodeOut::Value(hot_opaque_val(r)));
    }
    let unknown = |ty: &str| hot_unknown_node_method(method, ty);
    let next = match kind {
        NodeKind::Button(b) => NodeKind::Button(match m {
            NodeM::Fill => b.fill(hot_color(a, c, 0)?),
            NodeM::Stroke => b.stroke(hot_stroke(a, c, 0, HotNum::Step)?),
            NodeM::Small => b.small(),
            NodeM::Frame => b.frame(hot_bool(a, c, 0)?),
            NodeM::FrameWhenInactive => b.frame_when_inactive(hot_bool(a, c, 0)?),
            NodeM::Sense => b.sense(hot_opaque(a, c, 0, "a Sense")?),
            NodeM::MinSize => b.min_size(hot_num2(a, c, 0, HotNum::Step)?),
            NodeM::CornerRadius => b.corner_radius(hot_corner_radius(a, c, 0)?),
            NodeM::Selected => b.selected(hot_bool(a, c, 0)?),
            NodeM::Gap => b.gap(hot_num(a, c, 0, HotNum::Step)?),
            NodeM::WrapMode => b.wrap_mode(hot_enum(a, c, 0, "TextWrapMode")?),
            NodeM::Wrap => b.wrap(),
            NodeM::Truncate => b.truncate(),
            NodeM::ShortcutText => b.shortcut_text(hot_widget_text(a, c, 0)?),
            NodeM::LeftText => b.left_text(hot_widget_text(a, c, 0)?),
            NodeM::RightText => b.right_text(hot_widget_text(a, c, 0)?),
            _ => return ::std::result::Result::Err(unknown("Button")),
        }),
        NodeKind::Label(l) => NodeKind::Label(match m {
            NodeM::WrapMode => l.wrap_mode(hot_enum(a, c, 0, "TextWrapMode")?),
            NodeM::Wrap => l.wrap(),
            NodeM::Truncate => l.truncate(),
            NodeM::Extend => l.extend(),
            NodeM::Halign => l.halign(hot_enum(a, c, 0, "Align")?),
            NodeM::Selectable => l.selectable(hot_bool(a, c, 0)?),
            NodeM::Sense => l.sense(hot_opaque(a, c, 0, "a Sense")?),
            NodeM::ShowTooltipWhenElided => l.show_tooltip_when_elided(hot_bool(a, c, 0)?),
            _ => return ::std::result::Result::Err(unknown("Label")),
        }),
        NodeKind::Separator(s) => NodeKind::Separator(match m {
            NodeM::Spacing => s.spacing(hot_num(a, c, 0, HotNum::Size)?),
            NodeM::Horizontal => s.horizontal(),
            NodeM::Vertical => s.vertical(),
            NodeM::Grow => s.grow(hot_f32_any(a, c, 0)?),
            NodeM::Shrink => s.shrink(hot_f32_any(a, c, 0)?),
            _ => return ::std::result::Result::Err(unknown("Separator")),
        }),
        NodeKind::Spinner(s) => NodeKind::Spinner(match m {
            NodeM::Size => s.size(hot_num(a, c, 0, HotNum::Size)?),
            NodeM::Color => s.color(hot_color(a, c, 0)?),
            _ => return ::std::result::Result::Err(unknown("Spinner")),
        }),
        NodeKind::ProgressBar(p) => NodeKind::ProgressBar(match m {
            NodeM::DesiredWidth => p.desired_width(hot_num(a, c, 0, HotNum::Size)?),
            NodeM::DesiredHeight => p.desired_height(hot_num(a, c, 0, HotNum::Size)?),
            NodeM::Fill => p.fill(hot_color(a, c, 0)?),
            NodeM::Text => p.text(hot_widget_text(a, c, 0)?),
            NodeM::ShowPercentage => p.show_percentage(),
            NodeM::Animate => p.animate(hot_bool(a, c, 0)?),
            NodeM::CornerRadius => p.corner_radius(hot_corner_radius(a, c, 0)?),
            _ => return ::std::result::Result::Err(unknown("ProgressBar")),
        }),
        NodeKind::Hyperlink(h) => NodeKind::Hyperlink(match m {
            NodeM::OpenInNewTab => h.open_in_new_tab(hot_bool(a, c, 0)?),
            _ => return ::std::result::Result::Err(unknown("Hyperlink")),
        }),
        NodeKind::Link(_) => return ::std::result::Result::Err(unknown("Link")),
        NodeKind::RadioButton(_) => return ::std::result::Result::Err(unknown("RadioButton")),
        other => {
            return ::std::result::Result::Err(unknown(other.type_name()));
        }
    };
    ::std::result::Result::Ok(NodeOut::Node(next))
}

/// Shows the widget `kind` in `ui` the way `how` says (`call` names the call, for messages).
pub fn hot_widget_show(
    kind: NodeKind,
    ui: &mut __egui::Ui,
    how: HotAdd,
    call: &str,
) -> ::std::result::Result<__egui::Response, ::std::string::String> {
    ::std::result::Result::Ok(match kind {
        NodeKind::Button(w) => how.add(ui, w),
        NodeKind::Label(w) => how.add(ui, w),
        NodeKind::Separator(w) => how.add(ui, w),
        NodeKind::Spinner(w) => how.add(ui, w),
        NodeKind::ProgressBar(w) => how.add(ui, w),
        NodeKind::Hyperlink(w) => how.add(ui, w),
        NodeKind::Link(w) => how.add(ui, w),
        NodeKind::RadioButton(w) => how.add(ui, w),
        k @ (NodeKind::Checkbox(_)
        | NodeKind::Slider(_)
        | NodeKind::DragValue(_)
        | NodeKind::TextEdit(_)) => return hot_place_widget_show(k, ui, how),
        other => {
            return ::std::result::Result::Err(format!(
                "`{call}` takes a widget; {} is a container, shown with `.show(ui, |ui| ..)`",
                other.type_name()
            ))
        }
    })
}

/// The widget node of argument `i` of `call` (taken out of the arguments).
pub fn hot_take_widget(
    args: &mut [hot_ui::RtVal<EguiBackend>],
    call: &str,
    i: usize,
) -> ::std::result::Result<NodeKind, ::std::string::String> {
    match args.get_mut(i) {
        ::std::option::Option::Some(slot @ hot_ui::RtVal::Node(_)) => {
            match ::std::mem::replace(slot, hot_ui::RtVal::Moved) {
                hot_ui::RtVal::Node(n) => ::std::result::Result::Ok(*n.0),
                _ => ::std::unreachable!("matched a node"),
            }
        }
        _ => ::std::result::Result::Err(hot_arg_error(
            &*args,
            call,
            i,
            "a widget (`Button::new(..)`, `Label::new(..)`, ...)",
        )),
    }
}
