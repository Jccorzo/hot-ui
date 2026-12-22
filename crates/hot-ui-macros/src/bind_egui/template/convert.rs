// Reading call arguments: `ArgSource` over both argument interfaces of `UiBackend` (a
// `Vec<RtVal>` for window and value methods, `Args` for builder methods), and conversions from
// interpreted values to egui types. Every reader fails with a message that names the call, the
// argument and what it got.

/// The arguments of one host call, read by position.
pub trait ArgSource {
    /// How many arguments there are.
    fn count(&self) -> usize;
    /// Argument `i` as plain data.
    fn data(&self, i: usize) -> ::std::option::Option<&hot_ui::HotVal>;
    /// Argument `i` when it is an interpreted closure.
    fn closure_at(
        &self,
        i: usize,
    ) -> ::std::option::Option<::std::rc::Rc<hot_ui::HotClosure<EguiBackend>>>;
    /// Whether argument `i` is the `ui` (`RtVal::Window`).
    fn is_ui(&self, i: usize) -> bool;
    /// Argument `i` when it is a `&mut` place of guest code.
    fn place_at(&self, i: usize) -> ::std::option::Option<hot_ui::HotPlace>;
    /// What argument `i` is, for messages.
    fn kind(&self, i: usize) -> &'static str;
}

impl ArgSource for [hot_ui::RtVal<EguiBackend>] {
    fn count(&self) -> usize {
        self.len()
    }

    fn data(&self, i: usize) -> ::std::option::Option<&hot_ui::HotVal> {
        self.get(i).and_then(hot_ui::RtVal::as_hot)
    }

    fn closure_at(
        &self,
        i: usize,
    ) -> ::std::option::Option<::std::rc::Rc<hot_ui::HotClosure<EguiBackend>>> {
        match self.get(i) {
            ::std::option::Option::Some(hot_ui::RtVal::Closure(c)) => {
                ::std::option::Option::Some(c.clone())
            }
            _ => ::std::option::Option::None,
        }
    }

    fn is_ui(&self, i: usize) -> bool {
        matches!(
            self.get(i),
            ::std::option::Option::Some(hot_ui::RtVal::Window)
        )
    }

    fn place_at(&self, i: usize) -> ::std::option::Option<hot_ui::HotPlace> {
        self.get(i).and_then(hot_ui::RtVal::as_place).cloned()
    }

    fn kind(&self, i: usize) -> &'static str {
        match self.get(i) {
            ::std::option::Option::Some(hot_ui::RtVal::MutRef(_)) => "a `&mut` place",
            ::std::option::Option::Some(v) => v.kind_name(),
            ::std::option::Option::None => "nothing",
        }
    }
}

impl ArgSource for hot_ui::Args<'_, EguiBackend> {
    fn count(&self) -> usize {
        self.len()
    }

    fn data(&self, i: usize) -> ::std::option::Option<&hot_ui::HotVal> {
        self.hot(i)
    }

    fn closure_at(
        &self,
        i: usize,
    ) -> ::std::option::Option<::std::rc::Rc<hot_ui::HotClosure<EguiBackend>>> {
        self.closure(i)
    }

    fn is_ui(&self, i: usize) -> bool {
        matches!(
            self.rt(i),
            ::std::option::Option::Some(hot_ui::RtVal::Window)
        )
    }

    fn place_at(&self, i: usize) -> ::std::option::Option<hot_ui::HotPlace> {
        self.place(i).cloned()
    }

    fn kind(&self, i: usize) -> &'static str {
        if self.place(i).is_some() {
            return "a `&mut` place";
        }
        self.kind_name(i).unwrap_or("nothing")
    }
}

/// What an argument is, for messages: the type name of an opaque value (`Color32`), else the
/// interpreter's kind name (`str`, `closure`).
pub fn hot_arg_kind<S: ArgSource + ?Sized>(args: &S, i: usize) -> ::std::string::String {
    if let ::std::option::Option::Some(p) = args.place_at(i) {
        return match p.get() {
            hot_ui::HotVal::Opaque(o) => format!("`&mut {}`", o.short_type_name()),
            v => format!("`&mut` {}", v.type_name()),
        };
    }
    match args.data(i) {
        ::std::option::Option::Some(hot_ui::HotVal::Opaque(o)) => o.short_type_name().to_string(),
        _ => args.kind(i).to_string(),
    }
}

/// The message for argument `i` of `call` that is not `what`.
pub fn hot_arg_error<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
    what: &str,
) -> ::std::string::String {
    if i >= args.count() {
        format!(
            "`{call}` expects {what} as argument {}, but got {} argument(s)",
            i + 1,
            args.count()
        )
    } else {
        format!(
            "`{call}` expects {what} as argument {}, got {}",
            i + 1,
            hot_arg_kind(args, i)
        )
    }
}

/// Fails unless there are exactly `n` arguments.
pub fn hot_arity<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    n: usize,
) -> ::std::result::Result<(), ::std::string::String> {
    if args.count() == n {
        ::std::result::Result::Ok(())
    } else {
        ::std::result::Result::Err(format!(
            "`{call}` takes {n} argument(s), got {}",
            args.count()
        ))
    }
}

/// Reads argument `i` with `conv`, or fails naming `what`.
pub fn hot_arg<S: ArgSource + ?Sized, T>(
    args: &S,
    call: &str,
    i: usize,
    what: &str,
    conv: impl FnOnce(&hot_ui::HotVal) -> ::std::option::Option<T>,
) -> ::std::result::Result<T, ::std::string::String> {
    args.data(i)
        .and_then(conv)
        .ok_or_else(|| hot_arg_error(args, call, i, what))
}

// Numbers. Every `f32` reader refuses NaN and numbers past `HOT_MAX_F32` (1e9), and refuses
// `+inf` unless its name says `_or_inf` (egui reads `f32::INFINITY` as "no limit" for a
// maximum size or a desired width); the `f64` readers refuse NaN and the infinities:
// egui `debug_assert!`s on non-finite numbers in many places, and a debug build is the dev
// loop. A number with a domain has a reader that checks it: `hot_extent` (`>= 0`), `hot_unit`
// (`0.0..=1.0`), `hot_text_size`, `hot_size2` and the ranges (`places.rs`).

/// The largest magnitude of an `f32` the bridge hands egui: a coordinate, a size, an offset.
/// egui adds and subtracts them (a position plus a size, an offset times a factor), and near
/// `f32::MAX` that overflows to an infinity and then to NaN, which egui asserts on.
pub const HOT_MAX_F32: f32 = 1e9;

/// `h` as an `f32` between `-HOT_MAX_F32` and `HOT_MAX_F32` (an integer or a float).
pub fn hot_to_f32(h: &hot_ui::HotVal) -> ::std::option::Option<f32> {
    h.as_float()
        .map(|f| f as f32)
        .filter(|f| f.abs() <= HOT_MAX_F32)
}

/// [`hot_to_f32`], or `+inf`.
pub fn hot_to_f32_or_inf(h: &hot_ui::HotVal) -> ::std::option::Option<f32> {
    h.as_float()
        .map(|f| f as f32)
        .filter(|f| f.abs() <= HOT_MAX_F32 || *f == f32::INFINITY)
}

/// Whether both parts of `v` are within [`HOT_MAX_F32`].
fn hot_vec_ok(x: f32, y: f32) -> bool {
    x.abs() <= HOT_MAX_F32 && y.abs() <= HOT_MAX_F32
}

/// Any number as an `f32`, NaN and the infinities included: for a value that is only data
/// (`vec2(..)`, `Rect::from_min_max(..)`), checked where it reaches egui, as compiled code
/// may build `vec2(f32::INFINITY, f32::INFINITY)` for a maximum size.
pub fn hot_f32_any<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<f32, ::std::string::String> {
    hot_arg(args, call, i, "a number", |h| h.as_float().map(|f| f as f32))
}

/// `impl Into<Pos2>` with any parts (checked by the caller).
pub fn hot_pos2_any<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::Pos2, ::std::string::String> {
    hot_arg(args, call, i, "a Pos2", |h| match h.downcast_opaque::<__egui::Pos2>() {
        ::std::option::Option::Some(p) => ::std::option::Option::Some(*p),
        ::std::option::Option::None => hot_float_pair(h).map(|(x, y)| __egui::pos2(x, y)),
    })
}

/// `impl Into<Vec2>` with any parts (checked by the caller).
pub fn hot_vec2_any<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::Vec2, ::std::string::String> {
    hot_arg(args, call, i, "a Vec2", hot_to_vec2_any)
}

/// An `f32` argument (an integer or a float) between -1e9 and 1e9.
pub fn hot_f32<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<f32, ::std::string::String> {
    hot_arg(args, call, i, "a number between -1e9 and 1e9", hot_to_f32)
}

/// A finite `f64` argument.
pub fn hot_f64<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<f64, ::std::string::String> {
    hot_arg(args, call, i, "a finite number", |h| {
        h.as_float().filter(|f| f.is_finite())
    })
}

/// A width or height (egui asserts on a negative one): a finite number `>= 0`.
pub fn hot_extent<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<f32, ::std::string::String> {
    hot_arg(args, call, i, "a size (a number from 0 to 1e9)", |h| {
        hot_to_f32(h).filter(|f| *f >= 0.0)
    })
}

/// A maximum width or height: a number `>= 0`, or `f32::INFINITY` for no limit.
pub fn hot_extent_or_inf<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<f32, ::std::string::String> {
    hot_arg(
        args,
        call,
        i,
        "a size (a number from 0 to 1e9, or `f32::INFINITY`)",
        |h| hot_to_f32_or_inf(h).filter(|f| *f >= 0.0),
    )
}

/// An opacity or a factor of `0.0..=1.0` (egui asserts it is in there).
pub fn hot_unit<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<f32, ::std::string::String> {
    hot_arg(args, call, i, "a number from 0.0 to 1.0", |h| {
        hot_to_f32(h).filter(|f| (0.0..=1.0).contains(f))
    })
}

/// A size (egui asserts on a negative one): a finite `Vec2` with both parts `>= 0`.
pub fn hot_size2<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::Vec2, ::std::string::String> {
    hot_arg(args, call, i, "a size (a Vec2 with both parts from 0 to 1e9)", |h| {
        hot_to_vec2(h).filter(|v| v.x >= 0.0 && v.y >= 0.0)
    })
}

/// A maximum size: a `Vec2` with both parts `>= 0`, each finite or `f32::INFINITY`.
pub fn hot_size2_or_inf<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::Vec2, ::std::string::String> {
    hot_arg(
        args,
        call,
        i,
        "a size (a Vec2 with both parts from 0 to 1e9, or `f32::INFINITY`)",
        |h| {
            hot_to_vec2_any(h).filter(|v| {
                [v.x, v.y]
                    .iter()
                    .all(|f| *f >= 0.0 && (*f <= HOT_MAX_F32 || *f == f32::INFINITY))
            })
        },
    )
}

/// A number of decimals of a `DragValue` or `Slider` (egui asserts it is below 100).
pub fn hot_decimals<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<usize, ::std::string::String> {
    hot_arg(args, call, i, "a number of decimals (0 to 99)", |h| {
        h.as_int()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n < 100)
    })
}

/// The largest grid row or column index the bridge passes to egui: a grid keeps a size per
/// row, so `Grid::start_row(n)` allocates `n` of them.
pub const HOT_MAX_GRID_INDEX: usize = 1 << 16;

/// A grid row or column count or index, at most [`HOT_MAX_GRID_INDEX`].
pub fn hot_grid_index<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<usize, ::std::string::String> {
    hot_arg(args, call, i, "a row or column number (0 to 65536)", |h| {
        h.as_int()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n <= HOT_MAX_GRID_INDEX)
    })
}

/// The longest list `ComboBox::show_index` shows: egui makes one row per index, each time the
/// popup is open.
pub const HOT_MAX_LIST_LEN: usize = 1 << 16;

/// A list length, at most [`HOT_MAX_LIST_LEN`].
pub fn hot_list_len<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<usize, ::std::string::String> {
    hot_arg(args, call, i, "a length (0 to 65536)", |h| {
        h.as_int()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n <= HOT_MAX_LIST_LEN)
    })
}

/// The largest text size the bridge passes to egui, in points. egui asserts on a size of 0 or
/// below, and rasterizes a glyph of the size asked: far past this, one label takes gigabytes.
pub const HOT_MAX_TEXT_SIZE: f32 = 2048.0;

/// A text size: a number above 0 and at most [`HOT_MAX_TEXT_SIZE`].
pub fn hot_text_size<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<f32, ::std::string::String> {
    hot_arg(args, call, i, "a text size (above 0, at most 2048)", |h| {
        h.as_float()
            .map(|f| f as f32)
            .filter(|f| *f > 0.0 && *f <= HOT_MAX_TEXT_SIZE)
    })
}

/// A `bool` argument.
pub fn hot_bool<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<bool, ::std::string::String> {
    hot_arg(args, call, i, "a bool", hot_ui::HotVal::as_bool)
}

/// A `usize` argument.
pub fn hot_usize<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<usize, ::std::string::String> {
    hot_arg(args, call, i, "a usize", |h| {
        h.as_u64().and_then(|n| usize::try_from(n).ok())
    })
}

/// A `u8` argument.
pub fn hot_u8<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<u8, ::std::string::String> {
    hot_arg(args, call, i, "a u8 (0..=255)", |h| {
        h.as_int().and_then(|n| u8::try_from(n).ok())
    })
}

/// A string argument.
pub fn hot_string<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<::std::string::String, ::std::string::String> {
    hot_arg(args, call, i, "a string", |h| {
        h.as_str().map(str::to_string)
    })
}

/// An opaque argument of type `T`.
pub fn hot_opaque<S: ArgSource + ?Sized, T: ::std::clone::Clone + 'static>(
    args: &S,
    call: &str,
    i: usize,
    what: &str,
) -> ::std::result::Result<T, ::std::string::String> {
    hot_arg(args, call, i, what, |h| h.downcast_opaque::<T>().cloned())
}

/// A closure argument.
pub fn hot_closure<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<::std::rc::Rc<hot_ui::HotClosure<EguiBackend>>, ::std::string::String> {
    args.closure_at(i)
        .ok_or_else(|| hot_arg_error(args, call, i, "a closure `|ui| ..`"))
}

/// Fails unless argument `i` is the `ui`.
pub fn hot_expect_ui<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<(), ::std::string::String> {
    if args.is_ui(i) {
        ::std::result::Result::Ok(())
    } else {
        ::std::result::Result::Err(hot_arg_error(args, call, i, "the `ui`"))
    }
}

/// Text for `impl Into<WidgetText>` (and `impl IntoAtoms`): a string, a `RichText` or a
/// `WidgetText`.
pub fn hot_to_widget_text(h: &hot_ui::HotVal) -> ::std::option::Option<__egui::WidgetText> {
    match h {
        hot_ui::HotVal::Str(s) => ::std::option::Option::Some(__egui::WidgetText::from(&**s)),
        hot_ui::HotVal::Opaque(o) => {
            if let ::std::option::Option::Some(r) = o.downcast_ref::<__egui::RichText>() {
                ::std::option::Option::Some(__egui::WidgetText::from(r.clone()))
            } else {
                o.downcast_ref::<__egui::WidgetText>().cloned()
            }
        }
        _ => ::std::option::Option::None,
    }
}

/// Text for `impl Into<RichText>`: a string or a `RichText`.
pub fn hot_to_rich_text(h: &hot_ui::HotVal) -> ::std::option::Option<__egui::RichText> {
    match h {
        hot_ui::HotVal::Str(s) => ::std::option::Option::Some(__egui::RichText::new(&**s)),
        hot_ui::HotVal::Opaque(o) => o.downcast_ref::<__egui::RichText>().cloned(),
        _ => ::std::option::Option::None,
    }
}

/// A `WidgetText` argument.
pub fn hot_widget_text<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::WidgetText, ::std::string::String> {
    hot_arg(
        args,
        call,
        i,
        "text (a string or RichText)",
        hot_to_widget_text,
    )
}

/// A `RichText` argument.
pub fn hot_rich_text<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::RichText, ::std::string::String> {
    hot_arg(
        args,
        call,
        i,
        "text (a string or RichText)",
        hot_to_rich_text,
    )
}

/// A float pair (`(1.0, 2.0)`, `[1.0, 2.0]`), the parts as `f32` (not checked).
fn hot_float_pair(h: &hot_ui::HotVal) -> ::std::option::Option<(f32, f32)> {
    let items: &[hot_ui::HotVal] = match h {
        hot_ui::HotVal::Tuple(t) => t,
        hot_ui::HotVal::List(l) => l,
        _ => return ::std::option::Option::None,
    };
    match items {
        [x, y] => ::std::option::Option::Some((x.as_float()? as f32, y.as_float()? as f32)),
        _ => ::std::option::Option::None,
    }
}

/// `impl Into<Vec2>` with any parts, the infinities and NaN included (checked by the caller).
pub fn hot_to_vec2_any(h: &hot_ui::HotVal) -> ::std::option::Option<__egui::Vec2> {
    if let ::std::option::Option::Some(v) = h.downcast_opaque::<__egui::Vec2>() {
        return ::std::option::Option::Some(*v);
    }
    hot_float_pair(h).map(|(x, y)| __egui::vec2(x, y))
}

/// `impl Into<Vec2>`: a `Vec2`, or a pair of numbers; both parts within [`HOT_MAX_F32`].
pub fn hot_to_vec2(h: &hot_ui::HotVal) -> ::std::option::Option<__egui::Vec2> {
    hot_to_vec2_any(h).filter(|v| hot_vec_ok(v.x, v.y))
}

/// A `Vec2` argument.
pub fn hot_vec2<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::Vec2, ::std::string::String> {
    hot_arg(args, call, i, "a Vec2 (both parts between -1e9 and 1e9)", hot_to_vec2)
}

/// `impl Into<Pos2>`: a `Pos2`, or a pair of numbers; both parts within [`HOT_MAX_F32`].
pub fn hot_to_pos2(h: &hot_ui::HotVal) -> ::std::option::Option<__egui::Pos2> {
    let p = match h.downcast_opaque::<__egui::Pos2>() {
        ::std::option::Option::Some(p) => *p,
        ::std::option::Option::None => hot_float_pair(h).map(|(x, y)| __egui::pos2(x, y))?,
    };
    ::std::option::Option::Some(p).filter(|p| hot_vec_ok(p.x, p.y))
}

/// A `Pos2` argument.
pub fn hot_pos2<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::Pos2, ::std::string::String> {
    hot_arg(args, call, i, "a Pos2 (both parts between -1e9 and 1e9)", hot_to_pos2)
}

/// A `Color32` argument.
pub fn hot_color<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::Color32, ::std::string::String> {
    hot_arg(args, call, i, "a Color32", |h| {
        h.downcast_opaque::<__egui::Color32>().copied()
    })
}

/// `impl Into<Stroke>`: a `Stroke`, or `(width, color)`; the width from 0 to 1e9.
pub fn hot_to_stroke(h: &hot_ui::HotVal) -> ::std::option::Option<__egui::Stroke> {
    if let ::std::option::Option::Some(s) = h.downcast_opaque::<__egui::Stroke>() {
        return ::std::option::Option::Some(*s).filter(|s| (0.0..=HOT_MAX_F32).contains(&s.width));
    }
    match h {
        hot_ui::HotVal::Tuple(t) => match &t[..] {
            [w, c] => ::std::option::Option::Some(__egui::Stroke::new(
                hot_to_f32(w).filter(|w| *w >= 0.0)?,
                *c.downcast_opaque::<__egui::Color32>()?,
            )),
            _ => ::std::option::Option::None,
        },
        _ => ::std::option::Option::None,
    }
}

/// A `Stroke` argument.
pub fn hot_stroke<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::Stroke, ::std::string::String> {
    hot_arg(
        args,
        call,
        i,
        "a Stroke or (width, Color32), the width from 0 to 1e9",
        hot_to_stroke,
    )
}

/// `impl Into<Margin>`: a `Margin`, an integer (`i8`), a float or a `Vec2`.
pub fn hot_to_margin(h: &hot_ui::HotVal) -> ::std::option::Option<__egui::Margin> {
    match h {
        hot_ui::HotVal::Int(n) => i8::try_from(*n).ok().map(__egui::Margin::from),
        hot_ui::HotVal::Float(f) if f.is_finite() => {
            ::std::option::Option::Some(__egui::Margin::from(*f as f32))
        }
        hot_ui::HotVal::Opaque(o) => o.downcast_ref::<__egui::Margin>().copied().or_else(|| {
            o.downcast_ref::<__egui::Vec2>()
                .filter(|v| v.is_finite())
                .map(|v| __egui::Margin::from(*v))
        }),
        _ => ::std::option::Option::None,
    }
}

/// A `Margin` argument.
pub fn hot_margin<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::Margin, ::std::string::String> {
    hot_arg(args, call, i, "a Margin, an i8 or a f32", hot_to_margin)
}

/// `impl Into<CornerRadius>`: a `CornerRadius`, an integer (`u8`) or a float.
pub fn hot_to_corner_radius(h: &hot_ui::HotVal) -> ::std::option::Option<__egui::CornerRadius> {
    match h {
        hot_ui::HotVal::Int(n) => u8::try_from(*n).ok().map(__egui::CornerRadius::from),
        hot_ui::HotVal::Float(f) if f.is_finite() => {
            ::std::option::Option::Some(__egui::CornerRadius::from(*f as f32))
        }
        hot_ui::HotVal::Opaque(o) => o.downcast_ref::<__egui::CornerRadius>().copied(),
        _ => ::std::option::Option::None,
    }
}

/// A `CornerRadius` argument.
pub fn hot_corner_radius<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::CornerRadius, ::std::string::String> {
    hot_arg(
        args,
        call,
        i,
        "a CornerRadius, a u8 or a f32",
        hot_to_corner_radius,
    )
}

/// `impl Into<Vec2b>`: a bool or a pair of bools.
pub fn hot_to_vec2b(h: &hot_ui::HotVal) -> ::std::option::Option<__egui::Vec2b> {
    match h {
        hot_ui::HotVal::Bool(b) => ::std::option::Option::Some(__egui::Vec2b::from(*b)),
        hot_ui::HotVal::Tuple(_) | hot_ui::HotVal::List(_) => {
            let items: &[hot_ui::HotVal] = match h {
                hot_ui::HotVal::Tuple(t) => t,
                hot_ui::HotVal::List(l) => l,
                _ => return ::std::option::Option::None,
            };
            match items {
                [x, y] => {
                    ::std::option::Option::Some(__egui::Vec2b::new(x.as_bool()?, y.as_bool()?))
                }
                _ => ::std::option::Option::None,
            }
        }
        hot_ui::HotVal::Opaque(o) => o.downcast_ref::<__egui::Vec2b>().copied(),
        _ => ::std::option::Option::None,
    }
}

/// A `Vec2b` argument.
pub fn hot_vec2b<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::Vec2b, ::std::string::String> {
    hot_arg(args, call, i, "a bool or [bool; 2]", hot_to_vec2b)
}

/// An enum argument: the egui value as an opaque value, or a unit variant of that enum written
/// in guest code (`Align::Center` read as a plain variant), resolved through `PathM`.
pub fn hot_to_enum<T: ::std::clone::Clone + 'static>(
    h: &hot_ui::HotVal,
    ty: &str,
) -> ::std::option::Option<T> {
    match h {
        hot_ui::HotVal::Opaque(o) => o.downcast_ref::<T>().cloned(),
        hot_ui::HotVal::Enum {
            ty: t,
            variant,
            fields: hot_ui::EnumFields::Unit,
        } if &**t == ty || t.is_empty() => {
            let path = [ty.to_string(), variant.to_string()];
            hot_path_data(&path).and_then(|v| v.downcast_opaque::<T>().cloned())
        }
        _ => ::std::option::Option::None,
    }
}

/// A value of egui enum `T` (named `ty`) as argument `i`.
pub fn hot_enum<S: ArgSource + ?Sized, T: ::std::clone::Clone + 'static>(
    args: &S,
    call: &str,
    i: usize,
    ty: &str,
) -> ::std::result::Result<T, ::std::string::String> {
    hot_arg(args, call, i, &format!("a {ty}"), |h| {
        hot_to_enum::<T>(h, ty)
    })
}

/// An id salt (`impl Hash`): hashes exactly as the compiled value it stands for would, so an
/// interpreted `ui.push_id(i, ..)` gets the same `Id` as the compiled one.
#[derive(Clone, Debug)]
pub enum HotSalt {
    /// A string (`&str` and `String` hash alike).
    Str(::std::rc::Rc<str>),
    /// An integer. egui's hasher widens every integer to 64 bits, so a value `>= 0` hashes as
    /// it does compiled whatever its type; below zero the widths differ, and the interpreted
    /// value has no type: a value that fits in an `i32` hashes as an `i32` (the type of an
    /// unsuffixed literal, `ui.push_id(-1, ..)`), a lower one as an `i64`. A negative `i8`,
    /// `i16`, `i64` or `isize` salt in `i32`'s range gets another id than compiled.
    Int(i64),
    /// A bool.
    Bool(bool),
    /// A char.
    Char(char),
    /// An `Id`.
    Id(__egui::Id),
    /// A tuple: its fields in order.
    Tuple(::std::vec::Vec<HotSalt>),
}

impl ::std::hash::Hash for HotSalt {
    fn hash<H: ::std::hash::Hasher>(&self, state: &mut H) {
        match self {
            HotSalt::Str(s) => (**s).hash(state),
            HotSalt::Int(n) => match i32::try_from(*n) {
                ::std::result::Result::Ok(m) if m < 0 => m.hash(state),
                _ => n.hash(state),
            },
            HotSalt::Bool(b) => b.hash(state),
            HotSalt::Char(c) => c.hash(state),
            HotSalt::Id(id) => id.hash(state),
            HotSalt::Tuple(items) => {
                for item in items {
                    item.hash(state);
                }
            }
        }
    }
}

/// Says once per process that a negative integer id salt is hashed as an `i32` (see
/// [`HotSalt::Int`]): the one case where an interpreted id may differ from the compiled one.
fn hot_warn_negative_salt(n: i64) {
    static WARNED: ::std::sync::atomic::AtomicBool = ::std::sync::atomic::AtomicBool::new(false);
    if !WARNED.swap(true, ::std::sync::atomic::Ordering::Relaxed) {
        eprintln!(
            "[hot-ui] note: the negative id salt {n} is hashed as an `i32`; if the compiled \
             code's salt is an `i8`, `i16`, `i64` or `isize`, its id differs from the \
             interpreted one (egui state such as a collapsed header or a scroll offset is not \
             shared between them)"
        );
    }
}

/// An id salt from a value: a string, an integer, a bool, a char, an `Id`, or a tuple of those.
pub fn hot_to_salt(h: &hot_ui::HotVal) -> ::std::option::Option<HotSalt> {
    ::std::option::Option::Some(match h {
        hot_ui::HotVal::Str(s) => HotSalt::Str(s.clone()),
        hot_ui::HotVal::Int(n) => {
            if *n < 0 {
                hot_warn_negative_salt(*n);
            }
            HotSalt::Int(*n)
        }
        hot_ui::HotVal::Bool(b) => HotSalt::Bool(*b),
        hot_ui::HotVal::Char(c) => HotSalt::Char(*c),
        hot_ui::HotVal::Tuple(items) => HotSalt::Tuple(
            items
                .iter()
                .map(hot_to_salt)
                .collect::<::std::option::Option<_>>()?,
        ),
        hot_ui::HotVal::Opaque(o) => HotSalt::Id(*o.downcast_ref::<__egui::Id>()?),
        _ => return ::std::option::Option::None,
    })
}

/// An id salt argument.
pub fn hot_salt<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<HotSalt, ::std::string::String> {
    hot_arg(
        args,
        call,
        i,
        "an id salt (a string, an integer, an Id or a tuple of those)",
        hot_to_salt,
    )
}

/// A value as a runtime value.
pub fn hot_data(v: hot_ui::HotVal) -> hot_ui::RtVal<EguiBackend> {
    hot_ui::RtVal::Data(v)
}

/// An egui value as an opaque value that prints as compiled code prints it: with its `Debug`
/// (`{:?}`), and its `Display` (`{}`) for the types that have one (`Vec2`, `Pos2`, `Rect`,
/// `TextStyle`, `FontFamily`). Every opaque value the bridge makes goes through here; a type
/// not listed prints as `<type name>`.
pub fn hot_val<T: ::std::clone::Clone + 'static>(v: T) -> hot_ui::HotVal {
    let any: &dyn ::std::any::Any = &v;
    macro_rules! shown {
        ($make:ident: $($t:ty),* $(,)?) => {$(
            if let ::std::option::Option::Some(x) = any.downcast_ref::<$t>() {
                return hot_ui::HotVal::$make(x.clone());
            }
        )*};
    }
    shown!(opaque_display:
        __egui::Vec2, __egui::Pos2, __egui::Rect, __egui::TextStyle, __egui::FontFamily,
    );
    shown!(opaque_debug:
        __egui::Color32, __egui::Rgba, __egui::Id, __egui::Sense, __egui::Margin,
        __egui::Stroke, __egui::CornerRadius, __egui::FontId, __egui::RichText,
        __egui::WidgetText, __egui::Align, __egui::Align2, __egui::Layout, __egui::Direction,
        __egui::TextWrapMode, __egui::CursorIcon, __egui::Response, __egui::Vec2b,
        __egui::Shadow, __egui::Order, __egui::PopupCloseBehavior, __egui::SliderClamping,
        __egui::SliderOrientation, __egui::Key, __egui::Modifiers, __egui::PointerButton,
        __egui::Frame,
    );
    hot_ui::HotVal::opaque(v)
}

/// An egui value as an opaque runtime value.
pub fn hot_opaque_val<T: ::std::clone::Clone + 'static>(v: T) -> hot_ui::RtVal<EguiBackend> {
    hot_ui::RtVal::Data(hot_val(v))
}

/// `Some(Ok(value))`, the answer of a method that ran.
pub fn hot_ok(
    v: hot_ui::RtVal<EguiBackend>,
) -> ::std::result::Result<::std::option::Option<hot_ui::RtVal<EguiBackend>>, ::std::string::String>
{
    ::std::result::Result::Ok(::std::option::Option::Some(v))
}

/// An `Option` of an egui value as an interpreted `Option`.
pub fn hot_opt_opaque<T: ::std::clone::Clone + 'static>(
    v: ::std::option::Option<T>,
) -> hot_ui::HotVal {
    match v {
        ::std::option::Option::Some(v) => hot_ui::HotVal::some(hot_val(v)),
        ::std::option::Option::None => hot_ui::HotVal::none(),
    }
}
