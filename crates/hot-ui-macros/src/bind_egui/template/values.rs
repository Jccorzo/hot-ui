// Value types, carried as opaque values: `RichText`, `WidgetText`, `Color32`, `Vec2`, `Pos2`,
// `Rect`, `Stroke`, `Margin`, `CornerRadius`, `Align`, `Direction`, `Layout`, `Sense`, `Id`,
// `TextStyle`, `FontId`, `FontFamily`, `TextWrapMode`, `CursorIcon`, `Context`, `Style`,
// `Visuals`. Their constructors (`FnM`), constants (`PathM`), methods (`ValM`), fields and
// operators.
//
// To add a value type: its constructors in `FnM`, constants in `PathM`, methods in `ValM`
// (`names.rs`), then arms in `hot_value_fn`, `hot_path_data`, `hot_value_method`,
// `hot_value_field` and `hot_value_binop` as it needs.

/// Calls value function `f` (`RichText::new`, `Color32::from_rgb`, `vec2`, ...).
pub fn hot_value_fn<S: ArgSource + ?Sized>(
    f: FnM,
    args: &S,
    _ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<hot_ui::RtVal<EguiBackend>, ::std::string::String> {
    let c = f.name();
    let n = |k: usize| hot_arity(args, c, k);
    let v = match f {
        FnM::RichTextNew => {
            n(1)?;
            hot_ui::HotVal::opaque(__egui::RichText::new(hot_string(args, c, 0)?))
        }
        FnM::WidgetTextFrom => {
            n(1)?;
            hot_ui::HotVal::opaque(hot_widget_text(args, c, 0)?)
        }
        FnM::Color32FromRgb => {
            n(3)?;
            hot_ui::HotVal::opaque(__egui::Color32::from_rgb(
                hot_u8(args, c, 0)?,
                hot_u8(args, c, 1)?,
                hot_u8(args, c, 2)?,
            ))
        }
        FnM::Color32FromRgba => {
            n(4)?;
            hot_ui::HotVal::opaque(__egui::Color32::from_rgba_unmultiplied(
                hot_u8(args, c, 0)?,
                hot_u8(args, c, 1)?,
                hot_u8(args, c, 2)?,
                hot_u8(args, c, 3)?,
            ))
        }
        FnM::Color32FromRgbaPremultiplied => {
            n(4)?;
            hot_ui::HotVal::opaque(__egui::Color32::from_rgba_premultiplied(
                hot_u8(args, c, 0)?,
                hot_u8(args, c, 1)?,
                hot_u8(args, c, 2)?,
                hot_u8(args, c, 3)?,
            ))
        }
        FnM::Color32FromGray => {
            n(1)?;
            hot_ui::HotVal::opaque(__egui::Color32::from_gray(hot_u8(args, c, 0)?))
        }
        FnM::Color32FromBlackAlpha => {
            n(1)?;
            hot_ui::HotVal::opaque(__egui::Color32::from_black_alpha(hot_u8(args, c, 0)?))
        }
        FnM::Color32FromWhiteAlpha => {
            n(1)?;
            hot_ui::HotVal::opaque(__egui::Color32::from_white_alpha(hot_u8(args, c, 0)?))
        }
        FnM::Color32FromHex => {
            n(1)?;
            match __egui::Color32::from_hex(&hot_string(args, c, 0)?) {
                ::std::result::Result::Ok(col) => hot_result(true, hot_ui::HotVal::opaque(col)),
                ::std::result::Result::Err(e) => {
                    hot_result(false, hot_ui::HotVal::str(format!("{e:?}")))
                }
            }
        }
        FnM::Vec2New | FnM::Vec2Fn => {
            n(2)?;
            hot_ui::HotVal::opaque(__egui::vec2(hot_f32(args, c, 0)?, hot_f32(args, c, 1)?))
        }
        FnM::Vec2Splat => {
            n(1)?;
            hot_ui::HotVal::opaque(__egui::Vec2::splat(hot_f32(args, c, 0)?))
        }
        FnM::Pos2New | FnM::Pos2Fn => {
            n(2)?;
            hot_ui::HotVal::opaque(__egui::pos2(hot_f32(args, c, 0)?, hot_f32(args, c, 1)?))
        }
        FnM::RectFromMinMax => {
            n(2)?;
            hot_ui::HotVal::opaque(__egui::Rect::from_min_max(
                hot_pos2(args, c, 0)?,
                hot_pos2(args, c, 1)?,
            ))
        }
        FnM::RectFromMinSize => {
            n(2)?;
            hot_ui::HotVal::opaque(__egui::Rect::from_min_size(
                hot_pos2(args, c, 0)?,
                hot_vec2(args, c, 1)?,
            ))
        }
        FnM::RectFromCenterSize => {
            n(2)?;
            hot_ui::HotVal::opaque(__egui::Rect::from_center_size(
                hot_pos2(args, c, 0)?,
                hot_vec2(args, c, 1)?,
            ))
        }
        FnM::StrokeNew => {
            n(2)?;
            hot_ui::HotVal::opaque(__egui::Stroke::new(
                hot_f32(args, c, 0)?,
                hot_color(args, c, 1)?,
            ))
        }
        FnM::MarginSame => {
            n(1)?;
            hot_ui::HotVal::opaque(__egui::Margin::same(hot_i8(args, c, 0)?))
        }
        FnM::MarginSymmetric => {
            n(2)?;
            hot_ui::HotVal::opaque(__egui::Margin::symmetric(
                hot_i8(args, c, 0)?,
                hot_i8(args, c, 1)?,
            ))
        }
        FnM::CornerRadiusSame => {
            n(1)?;
            hot_ui::HotVal::opaque(__egui::CornerRadius::same(hot_u8(args, c, 0)?))
        }
        FnM::LayoutLeftToRight
        | FnM::LayoutRightToLeft
        | FnM::LayoutTopDown
        | FnM::LayoutTopDownJustified
        | FnM::LayoutBottomUp => {
            n(1)?;
            let align: __egui::Align = hot_enum(args, c, 0, "Align")?;
            hot_ui::HotVal::opaque(match f {
                FnM::LayoutLeftToRight => __egui::Layout::left_to_right(align),
                FnM::LayoutRightToLeft => __egui::Layout::right_to_left(align),
                FnM::LayoutTopDown => __egui::Layout::top_down(align),
                FnM::LayoutTopDownJustified => __egui::Layout::top_down_justified(align),
                _ => __egui::Layout::bottom_up(align),
            })
        }
        FnM::LayoutCenteredAndJustified => {
            n(1)?;
            hot_ui::HotVal::opaque(__egui::Layout::centered_and_justified(hot_enum(
                args,
                c,
                0,
                "Direction",
            )?))
        }
        FnM::SenseHover => {
            n(0)?;
            hot_ui::HotVal::opaque(__egui::Sense::hover())
        }
        FnM::SenseClick => {
            n(0)?;
            hot_ui::HotVal::opaque(__egui::Sense::click())
        }
        FnM::SenseDrag => {
            n(0)?;
            hot_ui::HotVal::opaque(__egui::Sense::drag())
        }
        FnM::SenseClickAndDrag => {
            n(0)?;
            hot_ui::HotVal::opaque(__egui::Sense::click_and_drag())
        }
        FnM::IdNew => {
            n(1)?;
            hot_ui::HotVal::opaque(__egui::Id::new(hot_salt(args, c, 0)?))
        }
        FnM::FontIdNew => {
            n(2)?;
            hot_ui::HotVal::opaque(__egui::FontId::new(
                hot_text_size(args, c, 0)?,
                hot_enum(args, c, 1, "FontFamily")?,
            ))
        }
        FnM::FontIdProportional => {
            n(1)?;
            hot_ui::HotVal::opaque(__egui::FontId::proportional(hot_text_size(args, c, 0)?))
        }
        FnM::FontIdMonospace => {
            n(1)?;
            hot_ui::HotVal::opaque(__egui::FontId::monospace(hot_text_size(args, c, 0)?))
        }
        _ => {
            return ::std::result::Result::Err(format!(
                "`{c}` is not a value function of the egui bridge"
            ))
        }
    };
    ::std::result::Result::Ok(hot_ui::RtVal::Data(v))
}

/// An `i8` argument.
pub fn hot_i8<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<i8, ::std::string::String> {
    hot_arg(args, call, i, "an i8 (-128..=127)", |h| {
        h.as_int().and_then(|n| i8::try_from(n).ok())
    })
}

/// `Ok(v)` or `Err(v)` as an interpreted `Result`.
pub fn hot_result(ok: bool, v: hot_ui::HotVal) -> hot_ui::HotVal {
    hot_ui::HotVal::Enum {
        ty: ::std::rc::Rc::from("Result"),
        variant: ::std::rc::Rc::from(if ok { "Ok" } else { "Err" }),
        fields: hot_ui::EnumFields::Tuple(vec![v]),
    }
}

/// The value of a constant or unit variant at `path` (`Color32::RED`, `Align::Center`).
pub fn hot_path_data(path: &[::std::string::String]) -> ::std::option::Option<hot_ui::HotVal> {
    use __egui::Color32 as C;
    fn o<T: ::std::clone::Clone + 'static>(v: T) -> hot_ui::HotVal {
        hot_ui::HotVal::opaque(v)
    }
    ::std::option::Option::Some(match PathM::lookup_path(path)? {
        PathM::Color32Transparent => o(C::TRANSPARENT),
        PathM::Color32Black => o(C::BLACK),
        PathM::Color32DarkGray => o(C::DARK_GRAY),
        PathM::Color32Gray => o(C::GRAY),
        PathM::Color32LightGray => o(C::LIGHT_GRAY),
        PathM::Color32White => o(C::WHITE),
        PathM::Color32Brown => o(C::BROWN),
        PathM::Color32DarkRed => o(C::DARK_RED),
        PathM::Color32Red => o(C::RED),
        PathM::Color32LightRed => o(C::LIGHT_RED),
        PathM::Color32Cyan => o(C::CYAN),
        PathM::Color32Magenta => o(C::MAGENTA),
        PathM::Color32Yellow => o(C::YELLOW),
        PathM::Color32Orange => o(C::ORANGE),
        PathM::Color32LightYellow => o(C::LIGHT_YELLOW),
        PathM::Color32Khaki => o(C::KHAKI),
        PathM::Color32DarkGreen => o(C::DARK_GREEN),
        PathM::Color32Green => o(C::GREEN),
        PathM::Color32LightGreen => o(C::LIGHT_GREEN),
        PathM::Color32DarkBlue => o(C::DARK_BLUE),
        PathM::Color32Blue => o(C::BLUE),
        PathM::Color32LightBlue => o(C::LIGHT_BLUE),
        PathM::Color32Purple => o(C::PURPLE),
        PathM::Color32Gold => o(C::GOLD),
        PathM::Color32DebugColor => o(C::DEBUG_COLOR),
        PathM::Color32Placeholder => o(C::PLACEHOLDER),
        PathM::AlignMin => o(__egui::Align::Min),
        PathM::AlignCenter => o(__egui::Align::Center),
        PathM::AlignMax => o(__egui::Align::Max),
        PathM::AlignLeft => o(__egui::Align::LEFT),
        PathM::AlignRight => o(__egui::Align::RIGHT),
        PathM::AlignTop => o(__egui::Align::TOP),
        PathM::AlignBottom => o(__egui::Align::BOTTOM),
        PathM::DirectionLeftToRight => o(__egui::Direction::LeftToRight),
        PathM::DirectionRightToLeft => o(__egui::Direction::RightToLeft),
        PathM::DirectionTopDown => o(__egui::Direction::TopDown),
        PathM::DirectionBottomUp => o(__egui::Direction::BottomUp),
        PathM::TextStyleSmall => o(__egui::TextStyle::Small),
        PathM::TextStyleBody => o(__egui::TextStyle::Body),
        PathM::TextStyleMonospace => o(__egui::TextStyle::Monospace),
        PathM::TextStyleButton => o(__egui::TextStyle::Button),
        PathM::TextStyleHeading => o(__egui::TextStyle::Heading),
        PathM::FontFamilyProportional => o(__egui::FontFamily::Proportional),
        PathM::FontFamilyMonospace => o(__egui::FontFamily::Monospace),
        PathM::TextWrapModeExtend => o(__egui::TextWrapMode::Extend),
        PathM::TextWrapModeWrap => o(__egui::TextWrapMode::Wrap),
        PathM::TextWrapModeTruncate => o(__egui::TextWrapMode::Truncate),
        PathM::Vec2Zero => o(__egui::Vec2::ZERO),
        PathM::Vec2X => o(__egui::Vec2::X),
        PathM::Vec2Y => o(__egui::Vec2::Y),
        PathM::Vec2Infinity => o(__egui::Vec2::INFINITY),
        PathM::Pos2Zero => o(__egui::Pos2::ZERO),
        PathM::RectNothing => o(__egui::Rect::NOTHING),
        PathM::RectEverything => o(__egui::Rect::EVERYTHING),
        PathM::StrokeNone => o(__egui::Stroke::NONE),
        PathM::MarginZero => o(__egui::Margin::ZERO),
        PathM::CornerRadiusZero => o(__egui::CornerRadius::ZERO),
        PathM::SenseHover => o(__egui::Sense::HOVER),
        PathM::SenseClick => o(__egui::Sense::CLICK),
        PathM::SenseDrag => o(__egui::Sense::DRAG),
        PathM::CursorIconDefault => o(__egui::CursorIcon::Default),
        PathM::CursorIconPointingHand => o(__egui::CursorIcon::PointingHand),
        PathM::CursorIconText => o(__egui::CursorIcon::Text),
        PathM::CursorIconGrab => o(__egui::CursorIcon::Grab),
        PathM::CursorIconGrabbing => o(__egui::CursorIcon::Grabbing),
        PathM::CursorIconNotAllowed => o(__egui::CursorIcon::NotAllowed),
        PathM::CursorIconHelp => o(__egui::CursorIcon::Help),
        PathM::CursorIconWait => o(__egui::CursorIcon::Wait),
        PathM::CursorIconMove => o(__egui::CursorIcon::Move),
        PathM::SliderClampingNever => o(__egui::SliderClamping::Never),
        PathM::SliderClampingEdits => o(__egui::SliderClamping::Edits),
        PathM::SliderClampingAlways => o(__egui::SliderClamping::Always),
        PathM::SliderOrientationHorizontal => o(__egui::SliderOrientation::Horizontal),
        PathM::SliderOrientationVertical => o(__egui::SliderOrientation::Vertical),
        PathM::OrderBackground => o(__egui::Order::Background),
        PathM::OrderMiddle => o(__egui::Order::Middle),
        PathM::OrderForeground => o(__egui::Order::Foreground),
        PathM::OrderTooltip => o(__egui::Order::Tooltip),
        PathM::OrderDebug => o(__egui::Order::Debug),
        PathM::PopupCloseBehaviorCloseOnClick => o(__egui::PopupCloseBehavior::CloseOnClick),
        PathM::PopupCloseBehaviorCloseOnClickOutside => {
            o(__egui::PopupCloseBehavior::CloseOnClickOutside)
        }
        PathM::PopupCloseBehaviorIgnoreClicks => o(__egui::PopupCloseBehavior::IgnoreClicks),
        PathM::Align2LeftTop => o(__egui::Align2::LEFT_TOP),
        PathM::Align2CenterTop => o(__egui::Align2::CENTER_TOP),
        PathM::Align2RightTop => o(__egui::Align2::RIGHT_TOP),
        PathM::Align2LeftCenter => o(__egui::Align2::LEFT_CENTER),
        PathM::Align2CenterCenter => o(__egui::Align2::CENTER_CENTER),
        PathM::Align2RightCenter => o(__egui::Align2::RIGHT_CENTER),
        PathM::Align2LeftBottom => o(__egui::Align2::LEFT_BOTTOM),
        PathM::Align2CenterBottom => o(__egui::Align2::CENTER_BOTTOM),
        PathM::Align2RightBottom => o(__egui::Align2::RIGHT_BOTTOM),
    })
}

/// A method of a value type; `Ok(None)` when the type has no such method.
pub fn hot_value_method(
    o: &hot_ui::OpaqueVal,
    method: &str,
    args: &[hot_ui::RtVal<EguiBackend>],
    _ctx: &mut hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<EguiBackend>>, ::std::string::String>
{
    let ::std::option::Option::Some(m) = ValM::lookup(method) else {
        return ::std::result::Result::Ok(::std::option::Option::None);
    };
    let c = method;
    let n = |k: usize| hot_arity(args, c, k);
    let op = |v: hot_ui::HotVal| hot_ok(hot_data(v));
    fn opaque<T: ::std::clone::Clone + 'static>(v: T) -> hot_ui::HotVal {
        hot_ui::HotVal::opaque(v)
    }
    let float = |f: f32| hot_ui::HotVal::Float(f64::from(f));
    let none = || ::std::result::Result::Ok(::std::option::Option::None);
    // `.clone()` and `.into()` of any value of the bridge: the value itself.
    if matches!(m, ValM::Clone | ValM::Into) {
        n(0)?;
        return op(hot_ui::HotVal::Opaque(o.clone()));
    }
    if let ::std::option::Option::Some(t) = o.downcast_ref::<__egui::RichText>() {
        let t = t.clone();
        let v = match m {
            ValM::Size => t.size(hot_text_size(args, c, 0)?),
            ValM::ExtraLetterSpacing => t.extra_letter_spacing(hot_f32(args, c, 0)?),
            ValM::LineHeight => {
                t.line_height(hot_arg(args, c, 0, "an Option<f32>", |h| match h {
                    hot_ui::HotVal::Opt(::std::option::Option::None) => {
                        ::std::option::Option::Some(::std::option::Option::None)
                    }
                    hot_ui::HotVal::Opt(::std::option::Option::Some(f)) => {
                        f.as_float().map(|f| ::std::option::Option::Some(f as f32))
                    }
                    _ => ::std::option::Option::None,
                })?)
            }
            ValM::Family => t.family(hot_enum(args, c, 0, "FontFamily")?),
            ValM::Font => t.font(hot_opaque(args, c, 0, "a FontId")?),
            ValM::TextStyle => t.text_style(hot_enum(args, c, 0, "TextStyle")?),
            ValM::Heading => t.heading(),
            ValM::Monospace => t.monospace(),
            ValM::Code => t.code(),
            ValM::Strong => t.strong(),
            ValM::Weak => t.weak(),
            ValM::Underline => t.underline(),
            ValM::Strikethrough => t.strikethrough(),
            ValM::Italics => t.italics(),
            ValM::Small => t.small(),
            ValM::SmallRaised => t.small_raised(),
            ValM::Raised => t.raised(),
            ValM::BackgroundColor => t.background_color(hot_color(args, c, 0)?),
            ValM::Color => t.color(hot_color(args, c, 0)?),
            ValM::Text | ValM::ToString => {
                n(0)?;
                return op(hot_ui::HotVal::str(t.text()));
            }
            ValM::IsEmpty => {
                n(0)?;
                return op(hot_ui::HotVal::Bool(t.is_empty()));
            }
            _ => return none(),
        };
        let takes = usize::from(!matches!(
            m,
            ValM::Heading
                | ValM::Monospace
                | ValM::Code
                | ValM::Strong
                | ValM::Weak
                | ValM::Underline
                | ValM::Strikethrough
                | ValM::Italics
                | ValM::Small
                | ValM::SmallRaised
                | ValM::Raised
        ));
        n(takes)?;
        return op(opaque(v));
    }
    if let ::std::option::Option::Some(col) = o.downcast_ref::<__egui::Color32>() {
        let col = *col;
        let byte = |b: u8| hot_ui::HotVal::Int(i64::from(b));
        return match m {
            ValM::R => n(0).and_then(|_| op(byte(col.r()))),
            ValM::G => n(0).and_then(|_| op(byte(col.g()))),
            ValM::B => n(0).and_then(|_| op(byte(col.b()))),
            ValM::A => n(0).and_then(|_| op(byte(col.a()))),
            ValM::GammaMultiply => {
                n(1).and_then(|_| op(opaque(col.gamma_multiply(hot_f32(args, c, 0)?))))
            }
            ValM::LinearMultiply => {
                n(1).and_then(|_| op(opaque(col.linear_multiply(hot_f32(args, c, 0)?))))
            }
            ValM::ToOpaque => n(0).and_then(|_| op(opaque(col.to_opaque()))),
            ValM::Additive => n(0).and_then(|_| op(opaque(col.additive()))),
            ValM::IsOpaque => n(0).and_then(|_| op(hot_ui::HotVal::Bool(col.is_opaque()))),
            ValM::Intensity => n(0).and_then(|_| op(float(col.intensity()))),
            ValM::LerpToGamma => n(2).and_then(|_| {
                op(opaque(col.lerp_to_gamma(
                    hot_color(args, c, 0)?,
                    hot_f32(args, c, 1)?,
                )))
            }),
            ValM::Blend => n(1).and_then(|_| op(opaque(col.blend(hot_color(args, c, 0)?)))),
            _ => none(),
        };
    }
    if let ::std::option::Option::Some(v) = o.downcast_ref::<__egui::Vec2>() {
        let v = *v;
        return match m {
            ValM::Length => n(0).and_then(|_| op(float(v.length()))),
            ValM::LengthSq => n(0).and_then(|_| op(float(v.length_sq()))),
            ValM::Normalized => n(0).and_then(|_| op(opaque(v.normalized()))),
            ValM::Rot90 => n(0).and_then(|_| op(opaque(v.rot90()))),
            ValM::MinElem => n(0).and_then(|_| op(float(v.min_elem()))),
            ValM::MaxElem => n(0).and_then(|_| op(float(v.max_elem()))),
            ValM::Abs => n(0).and_then(|_| op(opaque(v.abs()))),
            ValM::Floor => n(0).and_then(|_| op(opaque(v.floor()))),
            ValM::Round => n(0).and_then(|_| op(opaque(v.round()))),
            ValM::Ceil => n(0).and_then(|_| op(opaque(v.ceil()))),
            ValM::ToPos2 => n(0).and_then(|_| op(opaque(v.to_pos2()))),
            _ => none(),
        };
    }
    if let ::std::option::Option::Some(p) = o.downcast_ref::<__egui::Pos2>() {
        let p = *p;
        return match m {
            ValM::ToVec2 => n(0).and_then(|_| op(opaque(p.to_vec2()))),
            ValM::Distance => n(1).and_then(|_| op(float(p.distance(hot_pos2(args, c, 0)?)))),
            ValM::Floor => n(0).and_then(|_| op(opaque(p.floor()))),
            ValM::Round => n(0).and_then(|_| op(opaque(p.round()))),
            ValM::Ceil => n(0).and_then(|_| op(opaque(p.ceil()))),
            _ => none(),
        };
    }
    if let ::std::option::Option::Some(r) = o.downcast_ref::<__egui::Rect>() {
        let r = *r;
        return match m {
            ValM::Width => n(0).and_then(|_| op(float(r.width()))),
            ValM::Height => n(0).and_then(|_| op(float(r.height()))),
            ValM::Size => n(0).and_then(|_| op(opaque(r.size()))),
            ValM::Center => n(0).and_then(|_| op(opaque(r.center()))),
            ValM::Area => n(0).and_then(|_| op(float(r.area()))),
            ValM::LeftTop => n(0).and_then(|_| op(opaque(r.left_top()))),
            ValM::RightBottom => n(0).and_then(|_| op(opaque(r.right_bottom()))),
            ValM::Contains => {
                n(1).and_then(|_| op(hot_ui::HotVal::Bool(r.contains(hot_pos2(args, c, 0)?))))
            }
            ValM::Expand => n(1).and_then(|_| op(opaque(r.expand(hot_f32(args, c, 0)?)))),
            ValM::Shrink => n(1).and_then(|_| op(opaque(r.shrink(hot_f32(args, c, 0)?)))),
            ValM::Translate => n(1).and_then(|_| op(opaque(r.translate(hot_vec2(args, c, 0)?)))),
            ValM::Floor => n(0).and_then(|_| op(opaque(r.floor()))),
            ValM::Round => n(0).and_then(|_| op(opaque(r.round()))),
            ValM::Ceil => n(0).and_then(|_| op(opaque(r.ceil()))),
            _ => none(),
        };
    }
    if let ::std::option::Option::Some(l) = o.downcast_ref::<__egui::Layout>() {
        let l = *l;
        return match m {
            ValM::WithMainWrap => {
                n(1).and_then(|_| op(opaque(l.with_main_wrap(hot_bool(args, c, 0)?))))
            }
            ValM::WithMainAlign => {
                n(1).and_then(|_| op(opaque(l.with_main_align(hot_enum(args, c, 0, "Align")?))))
            }
            ValM::WithCrossAlign => {
                n(1).and_then(|_| op(opaque(l.with_cross_align(hot_enum(args, c, 0, "Align")?))))
            }
            ValM::WithMainJustify => {
                n(1).and_then(|_| op(opaque(l.with_main_justify(hot_bool(args, c, 0)?))))
            }
            ValM::WithCrossJustify => {
                n(1).and_then(|_| op(opaque(l.with_cross_justify(hot_bool(args, c, 0)?))))
            }
            ValM::IsHorizontal => n(0).and_then(|_| op(hot_ui::HotVal::Bool(l.is_horizontal()))),
            ValM::IsVertical => n(0).and_then(|_| op(hot_ui::HotVal::Bool(l.is_vertical()))),
            _ => none(),
        };
    }
    if let ::std::option::Option::Some(a) = o.downcast_ref::<__egui::Align>() {
        let a = *a;
        return match m {
            ValM::Flip => n(0).and_then(|_| op(opaque(a.flip()))),
            ValM::ToFactor => n(0).and_then(|_| op(float(a.to_factor()))),
            _ => none(),
        };
    }
    if let ::std::option::Option::Some(id) = o.downcast_ref::<__egui::Id>() {
        let id = *id;
        return match m {
            ValM::With => n(1).and_then(|_| op(opaque(id.with(hot_salt(args, c, 0)?)))),
            ValM::Value => n(0).and_then(|_| op(hot_ui::HotVal::from_u64(id.value()))),
            _ => none(),
        };
    }
    if let ::std::option::Option::Some(s) = o.downcast_ref::<__egui::Sense>() {
        let s = *s;
        return match m {
            ValM::Union => n(1).and_then(|_| {
                op(opaque(
                    s | hot_opaque::<_, __egui::Sense>(args, c, 0, "a Sense")?,
                ))
            }),
            ValM::Interactive => n(0).and_then(|_| op(hot_ui::HotVal::Bool(s.interactive()))),
            _ => none(),
        };
    }
    if let ::std::option::Option::Some(cx) = o.downcast_ref::<__egui::Context>() {
        return match m {
            ValM::RequestRepaint => n(0).and_then(|_| {
                cx.request_repaint();
                op(hot_ui::HotVal::Unit)
            }),
            ValM::Time => n(0).and_then(|_| op(hot_ui::HotVal::Float(cx.time()))),
            ValM::PixelsPerPoint => n(0).and_then(|_| op(float(cx.pixels_per_point()))),
            ValM::IsPointerOverEgui => {
                n(0).and_then(|_| op(hot_ui::HotVal::Bool(cx.is_pointer_over_egui())))
            }
            ValM::ContentRect => n(0).and_then(|_| op(opaque(cx.content_rect()))),
            ValM::CumulativePassNr => {
                n(0).and_then(|_| op(hot_ui::HotVal::from_u64(cx.cumulative_pass_nr())))
            }
            _ => none(),
        };
    }
    if let ::std::option::Option::Some(t) = o.downcast_ref::<__egui::WidgetText>() {
        return match m {
            ValM::Text | ValM::ToString => n(0).and_then(|_| op(hot_ui::HotVal::str(t.text()))),
            ValM::IsEmpty => n(0).and_then(|_| op(hot_ui::HotVal::Bool(t.is_empty()))),
            _ => none(),
        };
    }
    none()
}

/// A field of a value type (`v.x`, `rect.min`, `stroke.width`, `visuals.dark_mode`).
pub fn hot_value_field(
    o: &hot_ui::OpaqueVal,
    field: &str,
) -> ::std::option::Option<hot_ui::HotVal> {
    let float = |f: f32| ::std::option::Option::Some(hot_ui::HotVal::Float(f64::from(f)));
    fn opaque<T: ::std::clone::Clone + 'static>(v: T) -> ::std::option::Option<hot_ui::HotVal> {
        ::std::option::Option::Some(hot_ui::HotVal::opaque(v))
    }
    if let ::std::option::Option::Some(v) = o.downcast_ref::<__egui::Vec2>() {
        return match field {
            "x" => float(v.x),
            "y" => float(v.y),
            _ => ::std::option::Option::None,
        };
    }
    if let ::std::option::Option::Some(p) = o.downcast_ref::<__egui::Pos2>() {
        return match field {
            "x" => float(p.x),
            "y" => float(p.y),
            _ => ::std::option::Option::None,
        };
    }
    if let ::std::option::Option::Some(r) = o.downcast_ref::<__egui::Rect>() {
        return match field {
            "min" => ::std::option::Option::Some(hot_ui::HotVal::opaque(r.min)),
            "max" => ::std::option::Option::Some(hot_ui::HotVal::opaque(r.max)),
            _ => ::std::option::Option::None,
        };
    }
    if let ::std::option::Option::Some(s) = o.downcast_ref::<__egui::Stroke>() {
        return match field {
            "width" => float(s.width),
            "color" => opaque(s.color),
            _ => ::std::option::Option::None,
        };
    }
    if let ::std::option::Option::Some(f) = o.downcast_ref::<__egui::FontId>() {
        return match field {
            "size" => float(f.size),
            "family" => ::std::option::Option::Some(hot_ui::HotVal::opaque(f.family.clone())),
            _ => ::std::option::Option::None,
        };
    }
    if let ::std::option::Option::Some(m) = o.downcast_ref::<__egui::Margin>() {
        let int = |n: i8| ::std::option::Option::Some(hot_ui::HotVal::Int(i64::from(n)));
        return match field {
            "left" => int(m.left),
            "right" => int(m.right),
            "top" => int(m.top),
            "bottom" => int(m.bottom),
            _ => ::std::option::Option::None,
        };
    }
    if let ::std::option::Option::Some(v) = o.downcast_ref::<__egui::Visuals>() {
        return match field {
            "dark_mode" => ::std::option::Option::Some(hot_ui::HotVal::Bool(v.dark_mode)),
            "override_text_color" => {
                ::std::option::Option::Some(hot_opt_opaque(v.override_text_color))
            }
            "hyperlink_color" => opaque(v.hyperlink_color),
            "faint_bg_color" => opaque(v.faint_bg_color),
            "extreme_bg_color" => opaque(v.extreme_bg_color),
            "warn_fg_color" => opaque(v.warn_fg_color),
            "error_fg_color" => opaque(v.error_fg_color),
            "window_fill" => opaque(v.window_fill),
            "panel_fill" => opaque(v.panel_fill),
            "window_stroke" => opaque(v.window_stroke),
            "selection" => ::std::option::Option::None,
            _ => ::std::option::Option::None,
        };
    }
    ::std::option::Option::None
}

/// `+ - * /` and `== !=` on value types (`a + b` for `Vec2`, `pos + vec`, `color == other`).
pub fn hot_value_binop(
    op: hot_ui::BinOp,
    lhs: &hot_ui::HotVal,
    rhs: &hot_ui::HotVal,
) -> ::std::result::Result<::std::option::Option<hot_ui::HotVal>, ::std::string::String> {
    use hot_ui::BinOp as B;
    let some = |v: hot_ui::HotVal| ::std::result::Result::Ok(::std::option::Option::Some(v));
    fn o<T: ::std::clone::Clone + 'static>(v: T) -> hot_ui::HotVal {
        hot_ui::HotVal::opaque(v)
    }
    let (hot_ui::HotVal::Opaque(l), r) = (lhs, rhs) else {
        // `2.0 * v`
        if let (B::Mul, ::std::option::Option::Some(f), ::std::option::Option::Some(v)) =
            (op, lhs.as_float(), rhs.downcast_opaque::<__egui::Vec2>())
        {
            return some(o(f as f32 * *v));
        }
        return ::std::result::Result::Ok(::std::option::Option::None);
    };
    if matches!(op, B::Eq | B::Ne) {
        let ::std::option::Option::Some(eq) = hot_value_eq(l, r) else {
            return ::std::result::Result::Ok(::std::option::Option::None);
        };
        return some(hot_ui::HotVal::Bool(eq == matches!(op, B::Eq)));
    }
    if let ::std::option::Option::Some(a) = l.downcast_ref::<__egui::Vec2>() {
        let a = *a;
        if let ::std::option::Option::Some(b) = r.downcast_opaque::<__egui::Vec2>() {
            return match op {
                B::Add => some(o(a + *b)),
                B::Sub => some(o(a - *b)),
                B::Mul => some(o(a * *b)),
                B::Div => some(o(a / *b)),
                _ => ::std::result::Result::Ok(::std::option::Option::None),
            };
        }
        if let ::std::option::Option::Some(f) = r.as_float() {
            let f = f as f32;
            return match op {
                B::Mul => some(o(a * f)),
                B::Div => some(o(a / f)),
                _ => ::std::result::Result::Ok(::std::option::Option::None),
            };
        }
    }
    if let ::std::option::Option::Some(a) = l.downcast_ref::<__egui::Pos2>() {
        let a = *a;
        if let ::std::option::Option::Some(b) = r.downcast_opaque::<__egui::Vec2>() {
            return match op {
                B::Add => some(o(a + *b)),
                B::Sub => some(o(a - *b)),
                _ => ::std::result::Result::Ok(::std::option::Option::None),
            };
        }
        if let ::std::option::Option::Some(b) = r.downcast_opaque::<__egui::Pos2>() {
            return match op {
                B::Sub => some(o(a - *b)),
                _ => ::std::result::Result::Ok(::std::option::Option::None),
            };
        }
    }
    ::std::result::Result::Ok(::std::option::Option::None)
}

/// Whether two values of the same value type are equal (`None` for other types).
fn hot_value_eq(l: &hot_ui::OpaqueVal, r: &hot_ui::HotVal) -> ::std::option::Option<bool> {
    fn same<T: PartialEq + 'static>(
        l: &hot_ui::OpaqueVal,
        r: &hot_ui::HotVal,
    ) -> ::std::option::Option<bool> {
        let a = l.downcast_ref::<T>()?;
        ::std::option::Option::Some(r.downcast_opaque::<T>().is_some_and(|b| a == b))
    }
    same::<__egui::Color32>(l, r)
        .or_else(|| same::<__egui::Vec2>(l, r))
        .or_else(|| same::<__egui::Pos2>(l, r))
        .or_else(|| same::<__egui::Rect>(l, r))
        .or_else(|| same::<__egui::Align>(l, r))
        .or_else(|| same::<__egui::Id>(l, r))
        .or_else(|| same::<__egui::Stroke>(l, r))
        .or_else(|| same::<__egui::TextStyle>(l, r))
        .or_else(|| same::<__egui::Direction>(l, r))
        .or_else(|| same::<__egui::Layout>(l, r))
        .or_else(|| same::<__egui::Sense>(l, r))
}

/// Registers every `PathM` constant in `table` too: the engine asks the backend's `path_value`
/// only for a path written in full, so `use egui::Color32; Color32::RED` reaches the constant
/// through the host table (registered as `Color32::RED`, which `egui::Color32::RED` ends with).
pub fn hot_register_paths(table: &mut hot_ui::HostTable<EguiBackend>) {
    for (name, _) in PathM::NAMES.iter().zip(PathM::ALL) {
        let path: ::std::vec::Vec<::std::string::String> =
            name.split("::").map(str::to_string).collect();
        if let ::std::option::Option::Some(v) = hot_path_data(&path) {
            table.register_const(name, v);
        }
    }
}
