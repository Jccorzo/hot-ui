// Widgets that write through `&mut`: `ui.checkbox(&mut on, ..)`, `ui.text_edit_singleline(&mut
// name)`, `ui.selectable_value(&mut mode, Mode::A, ..)`, and the borrowing builders
// `Checkbox::new`, `Slider::new`, `DragValue::new` and `TextEdit::singleline`/`multiline`.
//
// Guest code hands such a widget a place (`hot_ui::HotPlace`, an `RtVal::MutRef`). Showing the
// widget reads the place into a Rust local of the type egui wants (`HotLocal`), builds the egui
// widget over that local, shows it, and writes the place back when the local changed. A
// borrowing builder cannot hold its `&mut` past the call that made it, so its node keeps the
// place and its builder calls as ops (boxed `FnOnce(Slider<'a>) -> Slider<'a>`, converted when
// the method is called, so a wrong argument fails at its own line), replayed when it is shown.
//
// Numbers: an interpreted `Int` place is edited as an `i64`, a `Float` place as an `f64`, and
// written back as the same kind. egui clamps and steps the same way for every integer type and
// for `f32`/`f64` alike, but the interpreter cannot know the compiled type: a `u8` or an `f32`
// field is edited at `i64`/`f64` width here (a `DragValue` over a `u8` without a range stops at 0
// compiled, not interpreted; an `f32` slider rounds its value to `f32` compiled). Write the range
// to match the type, and use `f64` state where interpreted and compiled runs must agree bit for
// bit.
//
// To add a writing `ui` method: a `UiM` variant (`names.rs`) and an arm in `hot_ui_place_method`.
// To add a borrowing builder: a `NodeKind` variant (`nodes.rs`), a struct here with its ops, a
// constructor arm in `hot_place_widget_ctor`, method arms in `hot_place_widget_call` and a show
// arm in `hot_place_widget_show`.

/// A Rust type a widget edits, read from and written to an interpreted place.
pub trait HotLocal: ::std::marker::Sized + ::std::cmp::PartialEq {
    /// How messages name the place (`&mut bool`).
    const WHAT: &'static str;
    /// The value of the place as this type.
    fn from_place(v: &hot_ui::HotVal) -> ::std::option::Option<Self>;
    /// This value as the place holds it.
    fn to_place(&self) -> hot_ui::HotVal;
}

impl HotLocal for bool {
    const WHAT: &'static str = "`&mut bool`";
    fn from_place(v: &hot_ui::HotVal) -> ::std::option::Option<Self> {
        v.as_bool()
    }
    fn to_place(&self) -> hot_ui::HotVal {
        hot_ui::HotVal::Bool(*self)
    }
}

impl HotLocal for ::std::string::String {
    const WHAT: &'static str = "`&mut String`";
    fn from_place(v: &hot_ui::HotVal) -> ::std::option::Option<Self> {
        v.as_str().map(::std::string::ToString::to_string)
    }
    fn to_place(&self) -> hot_ui::HotVal {
        hot_ui::HotVal::str(self)
    }
}

impl HotLocal for i64 {
    const WHAT: &'static str = "an integer place (`&mut i64`)";
    fn from_place(v: &hot_ui::HotVal) -> ::std::option::Option<Self> {
        match v {
            hot_ui::HotVal::Int(i) => ::std::option::Option::Some(*i),
            _ => ::std::option::Option::None,
        }
    }
    fn to_place(&self) -> hot_ui::HotVal {
        hot_ui::HotVal::Int(*self)
    }
}

impl HotLocal for usize {
    const WHAT: &'static str = "`&mut usize`";
    fn from_place(v: &hot_ui::HotVal) -> ::std::option::Option<Self> {
        match v {
            hot_ui::HotVal::Int(i) => usize::try_from(*i).ok(),
            _ => ::std::option::Option::None,
        }
    }
    fn to_place(&self) -> hot_ui::HotVal {
        hot_ui::HotVal::Int(i64::try_from(*self).unwrap_or(i64::MAX))
    }
}

impl HotLocal for f64 {
    const WHAT: &'static str = "a float place (`&mut f64`)";
    fn from_place(v: &hot_ui::HotVal) -> ::std::option::Option<Self> {
        match v {
            hot_ui::HotVal::Float(f) => ::std::option::Option::Some(*f),
            _ => ::std::option::Option::None,
        }
    }
    fn to_place(&self) -> hot_ui::HotVal {
        hot_ui::HotVal::Float(*self)
    }
}

impl HotLocal for f32 {
    const WHAT: &'static str = "`&mut f32`";
    fn from_place(v: &hot_ui::HotVal) -> ::std::option::Option<Self> {
        match v {
            hot_ui::HotVal::Float(f) => ::std::option::Option::Some(*f as f32),
            _ => ::std::option::Option::None,
        }
    }
    fn to_place(&self) -> hot_ui::HotVal {
        hot_ui::HotVal::Float(f64::from(*self))
    }
}

impl HotLocal for __egui::Color32 {
    const WHAT: &'static str = "`&mut Color32`";
    fn from_place(v: &hot_ui::HotVal) -> ::std::option::Option<Self> {
        v.downcast_opaque::<__egui::Color32>().copied()
    }
    fn to_place(&self) -> hot_ui::HotVal {
        hot_val(*self)
    }
}

/// `[f32; N]` and `[u8; N]` places: lists of floats or integers.
macro_rules! hot_array_local {
    ($t:ty, $n:literal, $what:literal, $read:expr, $write:expr) => {
        impl HotLocal for [$t; $n] {
            const WHAT: &'static str = $what;
            fn from_place(v: &hot_ui::HotVal) -> ::std::option::Option<Self> {
                let hot_ui::HotVal::List(items) = v else {
                    return ::std::option::Option::None;
                };
                if items.len() != $n {
                    return ::std::option::Option::None;
                }
                let mut out = [<$t>::default(); $n];
                for (o, item) in out.iter_mut().zip(items.iter()) {
                    let read: fn(&hot_ui::HotVal) -> ::std::option::Option<$t> = $read;
                    *o = read(item)?;
                }
                ::std::option::Option::Some(out)
            }
            fn to_place(&self) -> hot_ui::HotVal {
                let write: fn($t) -> hot_ui::HotVal = $write;
                hot_ui::HotVal::list(self.iter().map(|x| write(*x)).collect())
            }
        }
    };
}

hot_array_local!(
    f32,
    3,
    "`&mut [f32; 3]`",
    |v| match v {
        hot_ui::HotVal::Float(f) => ::std::option::Option::Some(*f as f32),
        _ => ::std::option::Option::None,
    },
    |x| hot_ui::HotVal::Float(f64::from(x))
);
hot_array_local!(
    f32,
    4,
    "`&mut [f32; 4]`",
    |v| match v {
        hot_ui::HotVal::Float(f) => ::std::option::Option::Some(*f as f32),
        _ => ::std::option::Option::None,
    },
    |x| hot_ui::HotVal::Float(f64::from(x))
);
hot_array_local!(
    u8,
    3,
    "`&mut [u8; 3]`",
    |v| match v {
        hot_ui::HotVal::Int(i) => u8::try_from(*i).ok(),
        _ => ::std::option::Option::None,
    },
    |x| hot_ui::HotVal::Int(i64::from(x))
);
hot_array_local!(
    u8,
    4,
    "`&mut [u8; 4]`",
    |v| match v {
        hot_ui::HotVal::Int(i) => u8::try_from(*i).ok(),
        _ => ::std::option::Option::None,
    },
    |x| hot_ui::HotVal::Int(i64::from(x))
);

/// Any interpreted value, compared as Rust compares it: an enum variant, a struct, a number,
/// or a bridged egui value (`Color32`, ...) through its own `PartialEq`. What
/// `selectable_value` and `radio_value` edit.
#[derive(Clone, Debug)]
pub struct HotEq(pub hot_ui::HotVal);

impl ::std::cmp::PartialEq for HotEq {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (hot_ui::HotVal::Opaque(a), hot_ui::HotVal::Opaque(b)) => {
                hot_value_eq(a, &other.0).unwrap_or_else(|| a.same(b))
            }
            (a, b) => a == b,
        }
    }
}

impl HotLocal for HotEq {
    const WHAT: &'static str = "a `&mut` place";
    fn from_place(v: &hot_ui::HotVal) -> ::std::option::Option<Self> {
        ::std::option::Option::Some(HotEq(v.clone()))
    }
    fn to_place(&self) -> hot_ui::HotVal {
        self.0.clone()
    }
}

/// Argument `i` of `call` as a `&mut` place holding `what`.
pub fn hot_place<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
    what: &str,
) -> ::std::result::Result<hot_ui::HotPlace, ::std::string::String> {
    match args.place_at(i) {
        ::std::option::Option::Some(p) => ::std::result::Result::Ok(p),
        ::std::option::Option::None if args.data(i).is_some() => {
            ::std::result::Result::Err(format!(
                "{} (write `&mut` before it: egui writes the value back)",
                hot_arg_error(args, call, i, what)
            ))
        }
        ::std::option::Option::None => {
            ::std::result::Result::Err(hot_arg_error(args, call, i, what))
        }
    }
}

/// Reads `place` as a `T`, lets `f` edit it, and writes the place back when it changed.
pub fn hot_with_place<T: HotLocal, R>(
    place: &hot_ui::HotPlace,
    call: &str,
    f: impl ::std::ops::FnOnce(&mut T) -> R,
) -> ::std::result::Result<R, ::std::string::String> {
    let before = place.get();
    let ::std::option::Option::Some(mut local) = T::from_place(&before) else {
        return ::std::result::Result::Err(format!(
            "`{call}` edits {}, but the place holds {}",
            T::WHAT,
            hot_value_kind(&before)
        ));
    };
    let out = f(&mut local);
    if T::from_place(&before).is_none_or(|b| b != local) {
        place.set(local.to_place());
    }
    ::std::result::Result::Ok(out)
}

/// What a value is, for messages (`Color32` for a bridged value).
pub fn hot_value_kind(v: &hot_ui::HotVal) -> ::std::string::String {
    match v {
        hot_ui::HotVal::Opaque(o) => o.short_type_name().to_string(),
        hot_ui::HotVal::Int(_) => "an integer".to_string(),
        hot_ui::HotVal::Float(_) => "a float".to_string(),
        other => other.type_name().to_string(),
    }
}

/// The range of argument `i` of `call` (`0..=10`, `0.0..=1.0`, `0.0..=f64::INFINITY`): any
/// ends, as compiled egui takes them. A linear `Slider` cannot have an infinite end; that is
/// checked when the slider is shown, once `.logarithmic(..)` is known.
pub fn hot_range<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<HotRange, ::std::string::String> {
    hot_arg(
        args,
        call,
        i,
        "an inclusive range (`0..=10`, `0.0..=1.0`)",
        hot_to_range,
    )
}

/// The bounds of an inclusive range (`0..=10`, `0.0..=1.0`, the engine's range value read with
/// `HotVal::as_range`, or a host's `RangeInclusive<f64>`). An exclusive range (`0..10`) is not
/// one: `Slider::new` and `DragValue::range` take a `RangeInclusive`, as compiled. The ends may
/// be in either order (egui reverses the widget).
pub fn hot_to_range(v: &hot_ui::HotVal) -> ::std::option::Option<HotRange> {
    if let ::std::option::Option::Some((lo, hi, inclusive)) = v.as_range() {
        if !inclusive {
            return ::std::option::Option::None;
        }
        return ::std::option::Option::Some(match (lo, hi) {
            (hot_ui::HotVal::Int(a), hot_ui::HotVal::Int(b)) => HotRange::Int(*a, *b),
            (a, b) => HotRange::Float(a.as_float()?, b.as_float()?),
        });
    }
    let r = v.downcast_opaque::<::std::ops::RangeInclusive<f64>>()?;
    ::std::option::Option::Some(HotRange::Float(*r.start(), *r.end()))
}

/// An inclusive range of a slider or drag value.
#[derive(Clone, Copy, Debug)]
pub enum HotRange {
    /// `a..=b` of integers.
    Int(i64, i64),
    /// `a..=b` of floats.
    Float(f64, f64),
}

impl HotRange {
    /// Whether an end is infinite.
    pub fn is_infinite(self) -> bool {
        match self {
            HotRange::Int(..) => false,
            HotRange::Float(a, b) => a.is_infinite() || b.is_infinite(),
        }
    }

    /// The range in `i64`.
    pub fn ints(self) -> ::std::ops::RangeInclusive<i64> {
        match self {
            HotRange::Int(a, b) => a..=b,
            HotRange::Float(a, b) => (a as i64)..=(b as i64),
        }
    }

    /// The range in `f64`.
    pub fn floats(self) -> ::std::ops::RangeInclusive<f64> {
        match self {
            HotRange::Int(a, b) => (a as f64)..=(b as f64),
            HotRange::Float(a, b) => a..=b,
        }
    }
}

/// `Checkbox::new(&mut on, text)` / `Checkbox::without_text(&mut on)`.
pub struct HotCheckbox {
    /// The `&mut bool`.
    pub place: hot_ui::HotPlace,
    /// The label.
    pub text: ::std::option::Option<__egui::WidgetText>,
    /// `.indeterminate(..)`.
    pub indeterminate: bool,
}

/// `Slider::new(&mut v, range)` and its recorded builder calls.
pub struct HotSlider {
    /// The number it edits.
    pub place: hot_ui::HotPlace,
    /// Its range.
    pub range: HotRange,
    /// Whether `.logarithmic(true)` was called last (egui's linear slider asserts on an
    /// infinite end; a logarithmic one takes it).
    pub logarithmic: bool,
    /// Its builder calls.
    pub ops: ::std::vec::Vec<
        ::std::boxed::Box<dyn for<'a> ::std::ops::FnOnce(__egui::Slider<'a>) -> __egui::Slider<'a>>,
    >,
}

/// `DragValue::new(&mut v)` and its recorded builder calls.
pub struct HotDragValue {
    /// The number it edits.
    pub place: hot_ui::HotPlace,
    /// Its builder calls.
    pub ops: ::std::vec::Vec<
        ::std::boxed::Box<
            dyn for<'a> ::std::ops::FnOnce(__egui::DragValue<'a>) -> __egui::DragValue<'a>,
        >,
    >,
}

/// `TextEdit::singleline(&mut s)` / `TextEdit::multiline(&mut s)` and its recorded builder calls.
pub struct HotTextEdit {
    /// The `&mut String`.
    pub place: hot_ui::HotPlace,
    /// `multiline` rather than `singleline`.
    pub multiline: bool,
    /// Its builder calls.
    pub ops: ::std::vec::Vec<
        ::std::boxed::Box<
            dyn for<'t> ::std::ops::FnOnce(__egui::TextEdit<'t>) -> __egui::TextEdit<'t>,
        >,
    >,
}

/// Constructs a borrowing widget node for `f`; `Ok(None)` when `f` is not one.
pub fn hot_place_widget_ctor<S: ArgSource + ?Sized>(
    f: FnM,
    args: &S,
) -> ::std::result::Result<::std::option::Option<EguiNode>, ::std::string::String> {
    let c = f.name();
    let kind = match f {
        FnM::CheckboxNew => {
            hot_arity(args, c, 2)?;
            NodeKind::Checkbox(HotCheckbox {
                place: hot_place(args, c, 0, "`&mut bool`")?,
                text: ::std::option::Option::Some(hot_widget_text(args, c, 1)?),
                indeterminate: false,
            })
        }
        FnM::CheckboxWithoutText => {
            hot_arity(args, c, 1)?;
            NodeKind::Checkbox(HotCheckbox {
                place: hot_place(args, c, 0, "`&mut bool`")?,
                text: ::std::option::Option::None,
                indeterminate: false,
            })
        }
        FnM::SliderNew => {
            hot_arity(args, c, 2)?;
            NodeKind::Slider(HotSlider {
                place: hot_place(args, c, 0, "a `&mut` number")?,
                range: hot_range(args, c, 1)?,
                logarithmic: false,
                ops: ::std::vec::Vec::new(),
            })
        }
        FnM::DragValueNew => {
            hot_arity(args, c, 1)?;
            NodeKind::DragValue(HotDragValue {
                place: hot_place(args, c, 0, "a `&mut` number")?,
                ops: ::std::vec::Vec::new(),
            })
        }
        FnM::TextEditSingleline | FnM::TextEditMultiline => {
            hot_arity(args, c, 1)?;
            NodeKind::TextEdit(HotTextEdit {
                place: hot_place(args, c, 0, "`&mut String`")?,
                multiline: f == FnM::TextEditMultiline,
                ops: ::std::vec::Vec::new(),
            })
        }
        _ => return ::std::result::Result::Ok(::std::option::Option::None),
    };
    ::std::result::Result::Ok(::std::option::Option::Some(EguiNode::new(kind)))
}

/// Records builder method `m` on a borrowing widget (or shows it, `.ui(ui)`).
pub fn hot_place_widget_call(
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
        let r = hot_place_widget_show(kind, ui, HotAdd::Ui)?;
        return ::std::result::Result::Ok(NodeOut::Value(hot_opaque_val(r)));
    }
    let unknown = |ty: &str| hot_unknown_node_method(method, ty);
    let text = |i: usize| hot_widget_text(a, c, i);
    let next = match kind {
        NodeKind::Checkbox(mut w) => {
            match m {
                NodeM::Indeterminate => w.indeterminate = hot_bool(a, c, 0)?,
                _ => return ::std::result::Result::Err(unknown("Checkbox")),
            }
            NodeKind::Checkbox(w)
        }
        NodeKind::Slider(mut w) => {
            let op: ::std::boxed::Box<
                dyn for<'x> ::std::ops::FnOnce(__egui::Slider<'x>) -> __egui::Slider<'x>,
            > = match m {
                NodeM::Text => {
                    let t = text(0)?;
                    ::std::boxed::Box::new(move |s| s.text(t))
                }
                NodeM::TextColor => {
                    let v = hot_color(a, c, 0)?;
                    ::std::boxed::Box::new(move |s| s.text_color(v))
                }
                NodeM::Orientation => {
                    let v: __egui::SliderOrientation = hot_enum(a, c, 0, "SliderOrientation")?;
                    ::std::boxed::Box::new(move |s| s.orientation(v))
                }
                NodeM::Vertical => ::std::boxed::Box::new(|s| s.vertical()),
                NodeM::Clamping => {
                    let v: __egui::SliderClamping = hot_enum(a, c, 0, "SliderClamping")?;
                    ::std::boxed::Box::new(move |s| s.clamping(v))
                }
                NodeM::SmartAim => {
                    let v = hot_bool(a, c, 0)?;
                    ::std::boxed::Box::new(move |s| s.smart_aim(v))
                }
                NodeM::StepBy => {
                    let v = hot_f64_any(a, c, 0)?;
                    ::std::boxed::Box::new(move |s| s.step_by(v))
                }
                NodeM::TrailingFill => {
                    let v = hot_bool(a, c, 0)?;
                    ::std::boxed::Box::new(move |s| s.trailing_fill(v))
                }
                NodeM::Logarithmic => {
                    let v = hot_bool(a, c, 0)?;
                    w.logarithmic = v;
                    ::std::boxed::Box::new(move |s| s.logarithmic(v))
                }
                NodeM::ShowValue => {
                    let v = hot_bool(a, c, 0)?;
                    ::std::boxed::Box::new(move |s| s.show_value(v))
                }
                NodeM::DragValueSpeed => {
                    let v = hot_f64_any(a, c, 0)?;
                    ::std::boxed::Box::new(move |s| s.drag_value_speed(v))
                }
                NodeM::Prefix => {
                    let v = hot_string(a, c, 0)?;
                    ::std::boxed::Box::new(move |s| s.prefix(v))
                }
                NodeM::Suffix => {
                    let v = hot_string(a, c, 0)?;
                    ::std::boxed::Box::new(move |s| s.suffix(v))
                }
                NodeM::MinDecimals => {
                    let v = hot_decimals(a, c, 0)?;
                    ::std::boxed::Box::new(move |s| s.min_decimals(v))
                }
                NodeM::MaxDecimals => {
                    let v = hot_decimals(a, c, 0)?;
                    ::std::boxed::Box::new(move |s| s.max_decimals(v))
                }
                NodeM::FixedDecimals => {
                    let v = hot_decimals(a, c, 0)?;
                    ::std::boxed::Box::new(move |s| s.fixed_decimals(v))
                }
                NodeM::Integer => ::std::boxed::Box::new(|s| s.integer()),
                NodeM::UpdateWhileEditing => {
                    let v = hot_bool(a, c, 0)?;
                    ::std::boxed::Box::new(move |s| s.update_while_editing(v))
                }
                _ => return ::std::result::Result::Err(unknown("Slider")),
            };
            w.ops.push(op);
            NodeKind::Slider(w)
        }
        NodeKind::DragValue(mut w) => {
            let op: ::std::boxed::Box<
                dyn for<'x> ::std::ops::FnOnce(__egui::DragValue<'x>) -> __egui::DragValue<'x>,
            > = match m {
                NodeM::Speed => {
                    let v = hot_f64_any(a, c, 0)?;
                    ::std::boxed::Box::new(move |d| d.speed(v))
                }
                NodeM::Range => {
                    let r = hot_range(a, c, 0)?;
                    ::std::boxed::Box::new(move |d| match r {
                        HotRange::Int(..) => d.range(r.ints()),
                        HotRange::Float(..) => d.range(r.floats()),
                    })
                }
                NodeM::ClampExistingToRange => {
                    let v = hot_bool(a, c, 0)?;
                    ::std::boxed::Box::new(move |d| d.clamp_existing_to_range(v))
                }
                NodeM::Prefix => {
                    let v = hot_string(a, c, 0)?;
                    ::std::boxed::Box::new(move |d| d.prefix(v))
                }
                NodeM::Suffix => {
                    let v = hot_string(a, c, 0)?;
                    ::std::boxed::Box::new(move |d| d.suffix(v))
                }
                NodeM::MinDecimals => {
                    let v = hot_decimals(a, c, 0)?;
                    ::std::boxed::Box::new(move |d| d.min_decimals(v))
                }
                NodeM::MaxDecimals => {
                    let v = hot_decimals(a, c, 0)?;
                    ::std::boxed::Box::new(move |d| d.max_decimals(v))
                }
                NodeM::FixedDecimals => {
                    let v = hot_decimals(a, c, 0)?;
                    ::std::boxed::Box::new(move |d| d.fixed_decimals(v))
                }
                NodeM::UpdateWhileEditing => {
                    let v = hot_bool(a, c, 0)?;
                    ::std::boxed::Box::new(move |d| d.update_while_editing(v))
                }
                NodeM::MinSize => {
                    let v = hot_num2(a, c, 0, HotNum::Step)?;
                    ::std::boxed::Box::new(move |d| d.min_size(v))
                }
                _ => return ::std::result::Result::Err(unknown("DragValue")),
            };
            w.ops.push(op);
            NodeKind::DragValue(w)
        }
        NodeKind::TextEdit(mut w) => {
            let op: ::std::boxed::Box<
                dyn for<'x> ::std::ops::FnOnce(__egui::TextEdit<'x>) -> __egui::TextEdit<'x>,
            > = match m {
                NodeM::HintText => {
                    let t = text(0)?;
                    ::std::boxed::Box::new(move |e| e.hint_text(t))
                }
                NodeM::Password => {
                    let v = hot_bool(a, c, 0)?;
                    ::std::boxed::Box::new(move |e| e.password(v))
                }
                NodeM::DesiredWidth => {
                    let v = hot_f32_any(a, c, 0)?;
                    ::std::boxed::Box::new(move |e| e.desired_width(v))
                }
                NodeM::DesiredRows => {
                    let v = hot_text_rows(a, c, 0)?;
                    ::std::boxed::Box::new(move |e| e.desired_rows(v))
                }
                NodeM::CharLimit => {
                    let v = hot_usize(a, c, 0)?;
                    ::std::boxed::Box::new(move |e| e.char_limit(v))
                }
                NodeM::Interactive => {
                    let v = hot_bool(a, c, 0)?;
                    ::std::boxed::Box::new(move |e| e.interactive(v))
                }
                NodeM::CodeEditor => ::std::boxed::Box::new(|e| e.code_editor()),
                NodeM::Frame => {
                    let v: __egui::Frame = hot_opaque(a, c, 0, "a Frame")?;
                    ::std::boxed::Box::new(move |e| e.frame(v))
                }
                NodeM::Margin => {
                    let v = hot_margin(a, c, 0)?;
                    ::std::boxed::Box::new(move |e| e.margin(v))
                }
                NodeM::TextColor => {
                    let v = hot_color(a, c, 0)?;
                    ::std::boxed::Box::new(move |e| e.text_color(v))
                }
                NodeM::BackgroundColor => {
                    let v = hot_color(a, c, 0)?;
                    ::std::boxed::Box::new(move |e| e.background_color(v))
                }
                NodeM::ClipText => {
                    let v = hot_bool(a, c, 0)?;
                    ::std::boxed::Box::new(move |e| e.clip_text(v))
                }
                NodeM::LockFocus => {
                    let v = hot_bool(a, c, 0)?;
                    ::std::boxed::Box::new(move |e| e.lock_focus(v))
                }
                NodeM::CursorAtEnd => {
                    let v = hot_bool(a, c, 0)?;
                    ::std::boxed::Box::new(move |e| e.cursor_at_end(v))
                }
                NodeM::IdSalt => {
                    let v = hot_salt(a, c, 0)?;
                    ::std::boxed::Box::new(move |e| e.id_salt(v))
                }
                NodeM::HorizontalAlign => {
                    let v: __egui::Align = hot_enum(a, c, 0, "Align")?;
                    ::std::boxed::Box::new(move |e| e.horizontal_align(v))
                }
                NodeM::MinSize => {
                    let v = hot_num2(a, c, 0, HotNum::Step)?;
                    ::std::boxed::Box::new(move |e| e.min_size(v))
                }
                NodeM::Prefix => {
                    let t = text(0)?;
                    ::std::boxed::Box::new(move |e| e.prefix(t))
                }
                NodeM::Suffix => {
                    let t = text(0)?;
                    ::std::boxed::Box::new(move |e| e.suffix(t))
                }
                _ => return ::std::result::Result::Err(unknown("TextEdit")),
            };
            w.ops.push(op);
            NodeKind::TextEdit(w)
        }
        other => return ::std::result::Result::Err(unknown(other.type_name())),
    };
    ::std::result::Result::Ok(NodeOut::Node(next))
}

/// Shows a borrowing widget: reads its place, shows the egui widget over a local, writes the
/// place back when it changed. `Ok(None)` when `kind` is not a borrowing widget.
pub fn hot_place_widget_show(
    kind: NodeKind,
    ui: &mut __egui::Ui,
    how: HotAdd,
) -> ::std::result::Result<__egui::Response, ::std::string::String> {
    match kind {
        NodeKind::Checkbox(w) => hot_with_place::<bool, _>(&w.place, "Checkbox", |on| {
            let cb = match w.text {
                ::std::option::Option::Some(t) => __egui::Checkbox::new(on, t),
                ::std::option::Option::None => __egui::Checkbox::without_text(on),
            };
            how.add(ui, cb.indeterminate(w.indeterminate))
        }),
        NodeKind::Slider(w) => {
            let HotSlider {
                place,
                range,
                logarithmic,
                ops,
            } = w;
            if range.is_infinite() && !logarithmic {
                return ::std::result::Result::Err(::std::string::String::from(
                    "`Slider::new` with an infinite end (`0.0..=f64::INFINITY`) needs \
                     `.logarithmic(true)`: egui's linear slider cannot spread an infinite range",
                ));
            }
            match place.get() {
                hot_ui::HotVal::Int(_) => hot_with_place::<i64, _>(&place, "Slider::new", |v| {
                    let mut s = __egui::Slider::new(v, range.ints());
                    for op in ops {
                        s = op(s);
                    }
                    how.add(ui, s)
                }),
                _ => hot_with_place::<f64, _>(&place, "Slider::new", |v| {
                    let mut s = __egui::Slider::new(v, range.floats());
                    for op in ops {
                        s = op(s);
                    }
                    how.add(ui, s)
                }),
            }
        }
        NodeKind::DragValue(w) => {
            let HotDragValue { place, ops } = w;
            match place.get() {
                hot_ui::HotVal::Int(_) => hot_with_place::<i64, _>(&place, "DragValue::new", |v| {
                    let mut d = __egui::DragValue::new(v);
                    for op in ops {
                        d = op(d);
                    }
                    how.add(ui, d)
                }),
                _ => hot_with_place::<f64, _>(&place, "DragValue::new", |v| {
                    let mut d = __egui::DragValue::new(v);
                    for op in ops {
                        d = op(d);
                    }
                    how.add(ui, d)
                }),
            }
        }
        NodeKind::TextEdit(w) => {
            let HotTextEdit {
                place,
                multiline,
                ops,
            } = w;
            hot_with_place::<::std::string::String, _>(&place, "TextEdit", |s| {
                let mut e = if multiline {
                    __egui::TextEdit::multiline(s)
                } else {
                    __egui::TextEdit::singleline(s)
                };
                for op in ops {
                    e = op(e);
                }
                how.add(ui, e)
            })
        }
        other => ::std::result::Result::Err(format!("{} is not a widget", other.type_name())),
    }
}

/// A `ui` method that writes through a `&mut` place; `Ok(None)` when `m` is not one.
pub fn hot_ui_place_method(
    m: UiM,
    a: &[hot_ui::RtVal<EguiBackend>],
    ui: &mut __egui::Ui,
) -> ::std::result::Result<::std::option::Option<__egui::Response>, ::std::string::String> {
    let c = m.name();
    let n = |k: usize| hot_arity(a, c, k);
    let r = match m {
        UiM::Checkbox => {
            n(2)?;
            let p = hot_place(a, c, 0, "`&mut bool`")?;
            let t = hot_widget_text(a, c, 1)?;
            hot_with_place::<bool, _>(&p, c, |v| ui.checkbox(v, t))?
        }
        UiM::ToggleValue => {
            n(2)?;
            let p = hot_place(a, c, 0, "`&mut bool`")?;
            let t = hot_widget_text(a, c, 1)?;
            hot_with_place::<bool, _>(&p, c, |v| ui.toggle_value(v, t))?
        }
        UiM::RadioValue | UiM::SelectableValue => {
            n(3)?;
            let p = hot_place(a, c, 0, "a `&mut` place")?;
            let alt = HotEq(hot_arg(a, c, 1, "a value", |v| {
                ::std::option::Option::Some(v.clone())
            })?);
            let t = hot_widget_text(a, c, 2)?;
            hot_with_place::<HotEq, _>(&p, c, |v| {
                if m == UiM::RadioValue {
                    ui.radio_value(v, alt, t)
                } else {
                    ui.selectable_value(v, alt, t)
                }
            })?
        }
        UiM::TextEditSingleline | UiM::TextEditMultiline | UiM::CodeEditor => {
            n(1)?;
            let p = hot_place(a, c, 0, "`&mut String`")?;
            hot_with_place::<::std::string::String, _>(&p, c, |s| match m {
                UiM::TextEditSingleline => ui.text_edit_singleline(s),
                UiM::TextEditMultiline => ui.text_edit_multiline(s),
                _ => ui.code_editor(s),
            })?
        }
        UiM::DragAngle | UiM::DragAngleTau => {
            n(1)?;
            let p = hot_place(a, c, 0, "`&mut f32`")?;
            hot_with_place::<f32, _>(&p, c, |v| {
                if m == UiM::DragAngle {
                    ui.drag_angle(v)
                } else {
                    ui.drag_angle_tau(v)
                }
            })?
        }
        UiM::ColorEditButtonSrgba => {
            n(1)?;
            let p = hot_place(a, c, 0, "`&mut Color32`")?;
            hot_with_place::<__egui::Color32, _>(&p, c, |v| ui.color_edit_button_srgba(v))?
        }
        UiM::ColorEditButtonSrgb => {
            n(1)?;
            let p = hot_place(a, c, 0, "`&mut [u8; 3]`")?;
            hot_with_place::<[u8; 3], _>(&p, c, |v| ui.color_edit_button_srgb(v))?
        }
        UiM::ColorEditButtonRgb => {
            n(1)?;
            let p = hot_place(a, c, 0, "`&mut [f32; 3]`")?;
            hot_with_place::<[f32; 3], _>(&p, c, |v| ui.color_edit_button_rgb(v))?
        }
        UiM::ColorEditButtonSrgbaPremultiplied | UiM::ColorEditButtonSrgbaUnmultiplied => {
            n(1)?;
            let p = hot_place(a, c, 0, "`&mut [u8; 4]`")?;
            hot_with_place::<[u8; 4], _>(&p, c, |v| {
                if m == UiM::ColorEditButtonSrgbaPremultiplied {
                    ui.color_edit_button_srgba_premultiplied(v)
                } else {
                    ui.color_edit_button_srgba_unmultiplied(v)
                }
            })?
        }
        UiM::ColorEditButtonRgbaPremultiplied | UiM::ColorEditButtonRgbaUnmultiplied => {
            n(1)?;
            let p = hot_place(a, c, 0, "`&mut [f32; 4]`")?;
            hot_with_place::<[f32; 4], _>(&p, c, |v| {
                if m == UiM::ColorEditButtonRgbaPremultiplied {
                    ui.color_edit_button_rgba_premultiplied(v)
                } else {
                    ui.color_edit_button_rgba_unmultiplied(v)
                }
            })?
        }
        _ => return ::std::result::Result::Ok(::std::option::Option::None),
    };
    ::std::result::Result::Ok(::std::option::Option::Some(r))
}
