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

// Numbers. The bridge's promise is about egui with its own debug assertions off (a Cargo profile
// override for `egui`, `epaint`, `emath` and `ecolor`): nothing a view passes panics, aborts or
// stalls the host there, or breaks it for the frames after. Measured on egui 0.38.1 by running
// every call with every check of the bridge switched off, almost any number is harmless in that
// configuration: an infinite or huge size draws nothing useful for a frame and egui recovers.
// So a reader takes what compiled egui takes, and refuses only
//
// - what would still panic, abort or stall ([`hot_text_size`], [`hot_text_cost`],
//   [`hot_grid_row`], [`hot_list_len`]),
// - what egui would keep for good: a floating container's position or size that is not finite
//   ([`HotNum::Place`], [`HotNum::AreaSize`]) and a NaN scroll offset; the content of one is
//   checked after each call instead (`hot_guarded`),
// - NaN where egui asserts against it ([`HotNum::NotNan`]): it means nothing to egui, so
//   refusing it costs nothing, and it says where the mistake is.
//
// With egui's assertions on, interpreted code trips them exactly where compiled code does.
// Tests: `tests/contract.rs` (each refusal is needed), `tests/sweep.rs` (no panic, whatever is
// passed), `tests/accepts.rs` (compiled and interpreted accept the same and draw the same).

/// How far out a floating container (`Window`, `Area`, `Modal`, `Popup`) may be placed or
/// reach, in points (`f32::MAX / 256`). Past it egui's arithmetic on the container overflows to
/// infinity, then NaN, and egui keeps the NaN as the container's position: it never shows again.
pub const HOT_FAR: f32 = f32::MAX / 256.0;

/// The domain of a numeric parameter: which numbers the bridge passes to egui there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotNum {
    /// Any number, NaN and the infinities included.
    Any,
    /// Any but NaN (sizes, spaces, factors, scroll offsets).
    NotNan,
    /// Where a floating container goes (a position, an anchor's offset, a popup's gap): within
    /// [`HOT_FAR`] either way.
    Place,
    /// The size a floating container starts with: any down to `-HOT_FAR` (NaN is egui's own
    /// "default").
    AreaSize,
}

impl HotNum {
    /// Whether `f` is in the domain.
    pub fn ok(self, f: f32) -> bool {
        match self {
            HotNum::Any => true,
            HotNum::NotNan => !f.is_nan(),
            HotNum::Place => f.abs() <= HOT_FAR,
            HotNum::AreaSize => !(f < -HOT_FAR),
        }
    }

    /// The domain, for messages.
    pub fn what(self) -> &'static str {
        match self {
            HotNum::Any => "a number",
            HotNum::NotNan => "a number (not NaN)",
            HotNum::Place => "a finite position (within 1e36 points: egui would lose the container for good)",
            HotNum::AreaSize => "a size (not minus infinity: egui would lose the container for good)",
        }
    }
}

/// An `f32` argument (an integer or a float) in `domain`.
pub fn hot_num<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
    domain: HotNum,
) -> ::std::result::Result<f32, ::std::string::String> {
    hot_arg(args, call, i, domain.what(), |h| {
        h.as_float().map(|f| f as f32).filter(|f| domain.ok(*f))
    })
}

/// A `Vec2` argument (a `Vec2` or a pair of numbers), both parts in `domain`.
pub fn hot_num2<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
    domain: HotNum,
) -> ::std::result::Result<__egui::Vec2, ::std::string::String> {
    let what = match domain {
        HotNum::Any => ::std::string::String::from("a Vec2"),
        d => format!("a Vec2, each part {}", d.what()),
    };
    hot_arg(args, call, i, &what, |h| {
        hot_to_vec2_any(h).filter(|v| domain.ok(v.x) && domain.ok(v.y))
    })
}

/// A `Pos2` argument (a `Pos2` or a pair of numbers), both parts in `domain`.
pub fn hot_pos<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
    domain: HotNum,
) -> ::std::result::Result<__egui::Pos2, ::std::string::String> {
    let what = match domain {
        HotNum::Any => ::std::string::String::from("a Pos2"),
        d => format!("a Pos2, each part {}", d.what()),
    };
    hot_arg(args, call, i, &what, |h| {
        hot_to_pos2_any(h).filter(|p| domain.ok(p.x) && domain.ok(p.y))
    })
}

/// Any number as an `f32` (for values that are only data: `vec2(..)`, `Rect::from_min_max`).
pub fn hot_f32_any<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<f32, ::std::string::String> {
    hot_num(args, call, i, HotNum::Any)
}

/// Any number as an `f64`.
pub fn hot_f64_any<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<f64, ::std::string::String> {
    hot_arg(args, call, i, "a number", |h| h.as_float())
}

/// A `Vec2` with any parts.
pub fn hot_vec2_any<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::Vec2, ::std::string::String> {
    hot_num2(args, call, i, HotNum::Any)
}

/// A `Pos2` with any parts.
pub fn hot_pos2_any<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<__egui::Pos2, ::std::string::String> {
    hot_pos(args, call, i, HotNum::Any)
}

/// The largest `Grid::start_row`: egui allocates a row's state for every row before it
/// (linear time and memory; 1e7 rows take half a second a frame in a debug build, 1e9 run out of
/// memory).
pub const HOT_MAX_GRID_ROW: usize = 1 << 22;

/// A grid's first row number, at most [`HOT_MAX_GRID_ROW`].
pub fn hot_grid_row<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<usize, ::std::string::String> {
    hot_arg(args, call, i, "a row number (0 to 4194304)", |h| {
        h.as_int()
            .and_then(|n| usize::try_from(n).ok())
            .filter(|n| *n <= HOT_MAX_GRID_ROW)
    })
}

/// The longest list `ComboBox::show_index` shows: egui lays out one row per index on every
/// frame the popup is open, in linear time (about 3 s a frame at this length in a debug build;
/// compiled egui takes longer lists, only slower). A limit against a hang, not an egui panic.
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

/// The largest text size the bridge passes to egui, in points. egui rasterizes a glyph at the
/// size asked, in memory growing with its square: 1e5 runs out of memory and 1e9 panics, in any
/// build. (Glyphs past 1024 pixels are rasterized and then not drawn.)
pub const HOT_MAX_TEXT_SIZE: f32 = 4096.0;

/// A text size: from 0 to [`HOT_MAX_TEXT_SIZE`] (a negative one makes mirrored glyphs of its
/// magnitude, at the same cost).
pub fn hot_text_size<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
) -> ::std::result::Result<f32, ::std::string::String> {
    hot_arg(args, call, i, "a text size (0 to 4096)", |h| {
        h.as_float()
            .map(|f| f as f32)
            .filter(|f| (0.0..=HOT_MAX_TEXT_SIZE).contains(f))
    })
}

/// The glyph pixels one text of an explicit size may cost: for each distinct character, its
/// size in pixels squared. egui rasterizes each on the CPU, at about 5e-5 ms a pixel in a debug
/// build: under half a second.
pub const HOT_MAX_TEXT_PIXELS: f64 = 8_388_608.0;

/// The same for all the texts of a pass: about one full font atlas. egui clears a fuller one
/// every frame, and rasterizes every glyph again.
pub const HOT_MAX_PASS_PIXELS: f64 = 2.0 * HOT_MAX_TEXT_PIXELS;

/// The distinct text sizes a pass may ask for: every glyph is rasterized anew for each.
pub const HOT_MAX_TEXT_SIZES: usize = 128;

/// Up to this size in pixels a text's glyphs are not counted: they are cheap, and stay cached.
const HOT_FREE_TEXT_PX: f32 = 64.0;

/// What the texts of a pass have cost so far. Kept in the context's temporary data.
#[derive(Clone, Default)]
struct HotTextPass {
    /// The viewport and the number of its pass.
    pass: ::std::option::Option<(__egui::ViewportId, u64)>,
    sizes: ::std::collections::HashSet<u32>,
    glyphs: ::std::collections::HashSet<(char, u32)>,
    pixels: f64,
}

/// `Ok` unless showing `text` at `size` points would stall the host in egui's glyph
/// rasterizer, alone or with the texts this pass asked for before.
pub fn hot_text_cost(
    text: &str,
    size: f32,
    call: &str,
    ctx: &hot_ui::Ctx<'_, EguiBackend>,
) -> ::std::result::Result<(), ::std::string::String> {
    let ectx = match ctx.window.as_deref() {
        ::std::option::Option::Some(ui) => ::std::option::Option::Some(ui.ctx().clone()),
        ::std::option::Option::None => hot_context_in_pass(),
    };
    let ppp = ectx.as_ref().map_or(1.0, |c| c.pixels_per_point());
    let px = size * ppp;
    let mut count = |p: &mut HotTextPass| {
        p.sizes.insert(px.to_bits());
        if p.sizes.len() > HOT_MAX_TEXT_SIZES {
            return ::std::result::Result::Err(format!(
                "`{call}`: more than {HOT_MAX_TEXT_SIZES} different text sizes in one frame; egui draws every glyph anew for each size, which stalls the app (round the sizes)"
            ));
        }
        if px <= HOT_FREE_TEXT_PX {
            return ::std::result::Result::Ok(());
        }
        let each = f64::from(px) * f64::from(px);
        let mut distinct = ::std::collections::HashSet::<char>::new();
        distinct.extend(text.chars().filter(|c| !c.is_whitespace()));
        if distinct.len() as f64 * each > HOT_MAX_TEXT_PIXELS {
            let most = (HOT_MAX_TEXT_PIXELS / distinct.len() as f64).sqrt() / f64::from(ppp);
            return ::std::result::Result::Err(format!(
                "`{call}`: a text of {} different characters at {size} points: egui draws each glyph on the CPU at that size, which stalls the app; this text can go up to {most:.0} points",
                distinct.len()
            ));
        }
        for ch in distinct {
            if p.glyphs.insert((ch, px.to_bits())) {
                p.pixels += each;
            }
        }
        if p.pixels > HOT_MAX_PASS_PIXELS {
            return ::std::result::Result::Err(format!(
                "`{call}`: the large texts of this frame need more glyphs than egui's font atlas holds; it would draw them all again every frame, which stalls the app (make them smaller, or of fewer sizes)"
            ));
        }
        ::std::result::Result::Ok(())
    };
    let ::std::option::Option::Some(ectx) = ectx else {
        // Outside a pass there is no frame to add up over.
        return count(&mut ::std::default::Default::default());
    };
    let pass = ::std::option::Option::Some((ectx.viewport_id(), ectx.cumulative_pass_nr()));
    ectx.data_mut(|d| {
        let p = d.get_temp_mut_or_default::<HotTextPass>(__egui::Id::NULL);
        if p.pass != pass {
            *p = HotTextPass { pass, ..::std::default::Default::default() };
        }
        count(p)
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

/// `impl Into<Pos2>` with any parts (checked by the caller).
pub fn hot_to_pos2_any(h: &hot_ui::HotVal) -> ::std::option::Option<__egui::Pos2> {
    match h.downcast_opaque::<__egui::Pos2>() {
        ::std::option::Option::Some(p) => ::std::option::Option::Some(*p),
        ::std::option::Option::None => hot_float_pair(h).map(|(x, y)| __egui::pos2(x, y)),
    }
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

/// `impl Into<Stroke>`: a `Stroke`, or `(width, color)`, any width (checked by the caller).
pub fn hot_to_stroke(h: &hot_ui::HotVal) -> ::std::option::Option<__egui::Stroke> {
    if let ::std::option::Option::Some(s) = h.downcast_opaque::<__egui::Stroke>() {
        return ::std::option::Option::Some(*s);
    }
    match h {
        hot_ui::HotVal::Tuple(t) => match &t[..] {
            [w, c] => ::std::option::Option::Some(__egui::Stroke::new(
                w.as_float()? as f32,
                *c.downcast_opaque::<__egui::Color32>()?,
            )),
            _ => ::std::option::Option::None,
        },
        _ => ::std::option::Option::None,
    }
}

/// A `Stroke` argument whose width is in `domain`.
pub fn hot_stroke<S: ArgSource + ?Sized>(
    args: &S,
    call: &str,
    i: usize,
    domain: HotNum,
) -> ::std::result::Result<__egui::Stroke, ::std::string::String> {
    let what = format!("a Stroke or (width, Color32), the width {}", domain.what());
    hot_arg(args, call, i, &what, |h| {
        hot_to_stroke(h).filter(|s| domain.ok(s.width))
    })
}

/// `impl Into<Margin>`: a `Margin`, an integer (`i8`), a float or a `Vec2`.
pub fn hot_to_margin(h: &hot_ui::HotVal) -> ::std::option::Option<__egui::Margin> {
    match h {
        hot_ui::HotVal::Int(n) => i8::try_from(*n).ok().map(__egui::Margin::from),
        hot_ui::HotVal::Float(f) => ::std::option::Option::Some(__egui::Margin::from(*f as f32)),
        hot_ui::HotVal::Opaque(o) => o.downcast_ref::<__egui::Margin>().copied().or_else(|| {
            o.downcast_ref::<__egui::Vec2>()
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
        hot_ui::HotVal::Float(f) => {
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
#[derive(Clone)]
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
    /// An `IdSalt`.
    Salt(__egui::IdSalt),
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
            HotSalt::Salt(salt) => salt.hash(state),
            HotSalt::Tuple(items) => {
                for item in items {
                    item.hash(state);
                }
            }
        }
    }
}

/// As the value it stands for: with its debug assertions on, egui prints an `Id` with the
/// source it was made from (`Id::unique("a")`).
impl ::std::fmt::Debug for HotSalt {
    fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        match self {
            HotSalt::Str(s) => ::std::fmt::Debug::fmt(s, f),
            HotSalt::Int(n) => ::std::fmt::Debug::fmt(n, f),
            HotSalt::Bool(b) => ::std::fmt::Debug::fmt(b, f),
            HotSalt::Char(c) => ::std::fmt::Debug::fmt(c, f),
            HotSalt::Id(id) => ::std::fmt::Debug::fmt(id, f),
            HotSalt::Salt(salt) => ::std::fmt::Debug::fmt(salt, f),
            HotSalt::Tuple(items) => {
                let mut t = f.debug_tuple("");
                for item in items {
                    t.field(item);
                }
                t.finish()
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

/// An id salt from a value: a string, an integer, a bool, a char, an `Id`, an `IdSalt`, or a tuple of
/// those.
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
        hot_ui::HotVal::Opaque(o) => match o.downcast_ref::<__egui::Id>() {
            ::std::option::Option::Some(id) => HotSalt::Id(*id),
            ::std::option::Option::None => HotSalt::Salt(*o.downcast_ref::<__egui::IdSalt>()?),
        },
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
        "an id salt (a string, an integer, an Id, an IdSalt or a tuple of those)",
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
        __egui::Color32, __egui::Rgba, __egui::Id, __egui::IdSalt, __egui::Sense, __egui::Margin,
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
