//! Every method and function of the bridge, driven from its name tables, fed bad numbers:
//! NaN, both infinities, -1, 0, `f32::MAX`, `1e30`, a tiny value, and the integer extremes, in
//! every numeric parameter (plain numbers, the parts of a `Vec2`/`Pos2`, the ends of a range,
//! the value a `&mut` place holds), plus huge and NUL-laden strings. Each call must give a
//! diagnostic or a frame; never a panic (with egui's debug assertions off, as this example's
//! profile sets), never a long stall, and never a host container that stays broken.
//!
//! Each bad value also runs in a rotating context (each layout direction, a wrapping layout,
//! a grid, a window and an area of the host's), is repeated when it is a moderate number, is
//! followed by a rotating partner call and by a label, and the host then draws in the same
//! `ui`: a panic anywhere in that frame is a failure. After a floating container of the host's,
//! good frames follow, and it must show again.
//!
//! The parameters are found by probing: each callable is called with candidate arguments of
//! every kind the bridge reads, position by position, until its error stops naming that
//! position. A name the sweep cannot find working arguments for must be listed in
//! [`NOT_SWEPT`] with the reason, so a method added to the tables is swept or explained.

#![cfg(feature = "vm")]

mod common;

use std::collections::BTreeSet;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::rc::Rc;
use std::time::{Duration, Instant};

use egui_demo::EguiBackend;
use egui_demo::hot_egui::{
    FnM, NodeM, PathM, RespM, UiM, ValM, hot_call_fn, hot_node_arity, hot_node_call, hot_path_data,
    hot_repair_ui, hot_response_method, hot_ui_method, hot_value_method,
};
use hot_ui::{Args, Ctx, HotClosure, HotEngine, HotPlace, HotVal, NodeCall, RtVal};

type R = RtVal<EguiBackend>;

/// Names the sweep does not reach, and why.
const NOT_SWEPT: &[(&str, &str)] = &[];

/// The closures a call may take, made by the engine.
struct Closures {
    ui: Rc<HotClosure<EguiBackend>>,
    index: Rc<HotClosure<EguiBackend>>,
    none: Rc<HotClosure<EguiBackend>>,
}

fn closures() -> Closures {
    let mut engine = HotEngine::new(hot_ui::EvalLimits::DEFAULT);
    engine
        .upsert_module(
            "c",
            "pub fn ui() { |ui: &mut egui::Ui| { ui.label(\"in\"); } }\n\
             pub fn index() { |i: usize| format!(\"item {i}\") }\n\
             pub fn none() { || {} }\n",
        )
        .expect("the closures compile");
    let backend = EguiBackend::current();
    let get = |f: &str| match engine.call(&backend, "c", f, vec![], None, None, &mut ()) {
        Ok(RtVal::Closure(c)) => c,
        Ok(other) => panic!("{f}: not a closure: {}", other.kind_name()),
        Err(d) => panic!("{f}: {}", d.one_line()),
    };
    let c = Closures {
        ui: get("ui"),
        index: get("index"),
        none: get("none"),
    };
    // The engine must outlive the closures' module.
    std::mem::forget(engine);
    c
}

/// A kind of argument: how to make one, and how to make the bad ones of its kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Float,
    Int,
    Str,
    Bool,
    Vec2,
    Pos2,
    IntRange,
    FloatRange,
    UiClosure,
    IndexClosure,
    NoArgClosure,
    Window,
    Context,
    Response,
    FloatPlace,
    IntPlace,
    BoolPlace,
    StrPlace,
    Color32Place,
    Rgb32Place,
    Rgba32Place,
    Rgb8Place,
    Rgba8Place,
    /// A constant of the tables (`Color32::RED`, `Align::Center`, ...), by its index in
    /// `PathM::ALL`.
    Path(usize),
    Id,
    IdSalt,
    RichText,
    Tuple2,
    Style,
    Frame,
    Layout,
    OptBool,
    OptFloat,
    OptAlign,
    FontId,
    /// A widget (`Label::new("x")`), made in the call.
    Node,
}

impl Kind {
    fn is_place(self) -> bool {
        matches!(
            self,
            Kind::FloatPlace
                | Kind::IntPlace
                | Kind::BoolPlace
                | Kind::StrPlace
                | Kind::Color32Place
                | Kind::Rgb32Place
                | Kind::Rgba32Place
                | Kind::Rgb8Place
                | Kind::Rgba8Place
        )
    }
}

fn place(v: HotVal) -> R {
    RtVal::MutRef(HotPlace::new(v))
}

fn list(v: Vec<HotVal>) -> HotVal {
    HotVal::list(v)
}

/// A good value of `kind`.
fn good(kind: Kind, c: &Closures, ctx: &egui::Context, response: &egui::Response) -> R {
    let d = RtVal::Data;
    match kind {
        Kind::Float => d(HotVal::Float(1.0)),
        Kind::Int => d(HotVal::Int(1)),
        Kind::Str => d(HotVal::str("x")),
        Kind::Bool => d(HotVal::Bool(true)),
        Kind::Vec2 => d(HotVal::opaque(egui::vec2(10.0, 10.0))),
        Kind::Pos2 => d(HotVal::opaque(egui::pos2(10.0, 10.0))),
        Kind::IntRange => d(HotVal::range(HotVal::Int(0), HotVal::Int(10), true)),
        Kind::FloatRange => d(HotVal::range(HotVal::Float(0.0), HotVal::Float(1.0), true)),
        Kind::UiClosure => RtVal::Closure(c.ui.clone()),
        Kind::IndexClosure => RtVal::Closure(c.index.clone()),
        Kind::NoArgClosure => RtVal::Closure(c.none.clone()),
        Kind::Window => RtVal::Window,
        Kind::Context => d(HotVal::opaque(ctx.clone())),
        Kind::Response => d(HotVal::opaque(response.clone())),
        Kind::FloatPlace => place(HotVal::Float(0.5)),
        Kind::IntPlace => place(HotVal::Int(1)),
        Kind::BoolPlace => place(HotVal::Bool(false)),
        Kind::StrPlace => place(HotVal::str("text")),
        Kind::Color32Place => place(HotVal::opaque(egui::Color32::RED)),
        Kind::Rgb32Place => place(list(vec![HotVal::Float(0.5); 3])),
        Kind::Rgba32Place => place(list(vec![HotVal::Float(0.5); 4])),
        Kind::Rgb8Place => place(list(vec![HotVal::Int(9); 3])),
        Kind::Rgba8Place => place(list(vec![HotVal::Int(9); 4])),
        Kind::Path(i) => d(path_value(i)),
        Kind::IdSalt => d(HotVal::opaque(egui::IdSalt::new("sweep"))),
        Kind::Id => d(HotVal::opaque(egui::Id::NULL.with("sweep"))),
        Kind::RichText => d(HotVal::opaque(egui::RichText::new("rich"))),
        Kind::Tuple2 => d(HotVal::tuple(vec![HotVal::Float(1.0), HotVal::Float(2.0)])),
        Kind::Style => d(HotVal::opaque(ctx.style_of(egui::Theme::Dark))),
        Kind::Frame => d(HotVal::opaque(egui::Frame::new())),
        Kind::Layout => d(HotVal::opaque(egui::Layout::left_to_right(
            egui::Align::Center,
        ))),
        Kind::OptBool => d(HotVal::some(HotVal::Bool(true))),
        Kind::OptFloat => d(HotVal::some(HotVal::Float(12.0))),
        Kind::OptAlign => d(HotVal::some(HotVal::opaque(egui::Align::Center))),
        Kind::FontId => d(HotVal::opaque(egui::FontId::proportional(12.0))),
        // Replaced by a node in `Sweep::call`.
        Kind::Node => d(HotVal::Unit),
    }
}

fn path_value(i: usize) -> HotVal {
    let name = PathM::NAMES[i];
    let path: Vec<String> = name.split("::").map(str::to_string).collect();
    hot_path_data(&path).unwrap_or_else(|| panic!("{name} has no value"))
}

/// The bad numbers.
fn bad_floats() -> Vec<f64> {
    vec![
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        -1.0,
        0.0,
        f64::from(f32::MAX),
        f64::MAX,
        1e30,
        -1e30,
        // Moderate, and repeated.
        6e7,
    ]
}

fn bad_ints() -> Vec<i64> {
    vec![-1, 0, i64::MAX, i64::MIN, 1 << 40, i64::from(i32::MAX)]
}

/// The bad values of `kind`, each with a label; empty for a kind without numbers.
fn bad(kind: Kind) -> Vec<(String, R)> {
    let d = RtVal::Data;
    let mut out: Vec<(String, R)> = Vec::new();
    let f32s = || bad_floats().into_iter().map(|f| f as f32);
    match kind {
        Kind::Float | Kind::Int => {
            for f in bad_floats() {
                out.push((format!("{f:e}"), d(HotVal::Float(f))));
            }
            for n in bad_ints() {
                out.push((format!("{n}"), d(HotVal::Int(n))));
            }
        }
        Kind::Vec2 | Kind::Pos2 | Kind::Tuple2 => {
            for f in f32s() {
                let v = match kind {
                    Kind::Vec2 => HotVal::opaque(egui::vec2(f, 1.0)),
                    Kind::Pos2 => HotVal::opaque(egui::pos2(1.0, f)),
                    _ => HotVal::tuple(vec![HotVal::Float(f64::from(f)), HotVal::Float(1.0)]),
                };
                out.push((format!("({f:e}, 1)"), d(v)));
            }
        }
        Kind::IntRange | Kind::FloatRange => {
            for f in bad_floats() {
                out.push((
                    format!("0.0..={f:e}"),
                    d(HotVal::range(HotVal::Float(0.0), HotVal::Float(f), true)),
                ));
                out.push((
                    format!("{f:e}..=1.0"),
                    d(HotVal::range(HotVal::Float(f), HotVal::Float(1.0), true)),
                ));
            }
            for n in bad_ints() {
                out.push((
                    format!("{n}..=0"),
                    d(HotVal::range(HotVal::Int(n), HotVal::Int(0), true)),
                ));
                out.push((
                    format!("0..={n}"),
                    d(HotVal::range(HotVal::Int(0), HotVal::Int(n), true)),
                ));
            }
        }
        Kind::FloatPlace => {
            for f in bad_floats() {
                out.push((format!("&mut {f:e}"), place(HotVal::Float(f))));
            }
        }
        Kind::OptFloat => {
            for f in bad_floats() {
                out.push((format!("Some({f:e})"), d(HotVal::some(HotVal::Float(f)))));
            }
        }
        Kind::IntPlace => {
            for n in bad_ints() {
                out.push((format!("&mut {n}"), place(HotVal::Int(n))));
            }
        }
        Kind::Rgb32Place | Kind::Rgba32Place => {
            let n = if kind == Kind::Rgb32Place { 3 } else { 4 };
            for f in bad_floats() {
                out.push((
                    format!("&mut [{f:e}; {n}]"),
                    place(list(vec![HotVal::Float(f); n])),
                ));
            }
        }
        Kind::Str | Kind::StrPlace => {
            // The engine's default string limit (`EvalLimits::max_string_bytes`).
            let huge = "wide ".repeat(16_384 / 5);
            let nul = "a\0b\0".repeat(10);
            let lines = "line\n".repeat(2_000);
            for (label, s) in [("16 KiB", huge), ("NULs", nul), ("2000 lines", lines)] {
                let v = HotVal::str(&s);
                out.push((
                    label.to_string(),
                    if kind == Kind::Str { d(v) } else { place(v) },
                ));
            }
        }
        _ => {}
    }
    out
}

/// The kinds to try, in order, for a parameter.
fn pool() -> Vec<Kind> {
    let mut kinds = vec![
        Kind::Float,
        Kind::Str,
        Kind::Bool,
        Kind::Vec2,
        Kind::Pos2,
        Kind::IntRange,
        Kind::FloatRange,
        Kind::UiClosure,
        Kind::IndexClosure,
        Kind::NoArgClosure,
        Kind::Window,
        Kind::Context,
        Kind::Response,
        Kind::FloatPlace,
        Kind::IntPlace,
        Kind::BoolPlace,
        Kind::StrPlace,
        Kind::Color32Place,
        Kind::Rgb32Place,
        Kind::Rgba32Place,
        Kind::Rgb8Place,
        Kind::Rgba8Place,
        Kind::Id,
        Kind::IdSalt,
        Kind::RichText,
        Kind::Tuple2,
        Kind::Style,
        Kind::Frame,
        Kind::Layout,
        Kind::OptBool,
        Kind::OptFloat,
        Kind::OptAlign,
        Kind::FontId,
        Kind::Node,
        Kind::Int,
    ];
    // One constant of each type the tables name.
    let mut seen = BTreeSet::new();
    for i in 0..PathM::NAMES.len() {
        if let HotVal::Opaque(o) = path_value(i)
            && seen.insert(o.type_name().to_string())
        {
            kinds.push(Kind::Path(i));
        }
    }
    kinds
}

/// What is called.
#[derive(Clone, Copy, Debug)]
enum Target {
    Ui(UiM),
    Fn(FnM),
    /// A builder method on the node `ctor` makes (with the ctor's arguments), then the node
    /// shown; with no method, the node only shown.
    Node(usize, Option<NodeM>),
    /// A method of the value `value` (an index in the sample values).
    Value(usize, &'static str),
}

/// A node constructor that works, its arguments, and how to show the node.
#[derive(Clone)]
struct NodeCtor {
    f: FnM,
    args: Vec<Kind>,
    finish: Finish,
}

#[derive(Clone, Copy, Debug)]
enum Finish {
    Add,
    /// `NodeM::Show` and friends, with these arguments.
    Method(NodeM, &'static [Kind]),
    Nothing,
}

const FINISHERS: &[Finish] = &[
    Finish::Add,
    Finish::Method(NodeM::Show, &[Kind::Window, Kind::UiClosure]),
    Finish::Method(NodeM::Show, &[Kind::Context, Kind::UiClosure]),
    Finish::Method(NodeM::Show, &[Kind::UiClosure]),
    Finish::Method(NodeM::Ui, &[Kind::Window, Kind::UiClosure]),
    Finish::Method(NodeM::ShowUi, &[Kind::Window, Kind::UiClosure]),
    Finish::Method(NodeM::ShowInside, &[Kind::Window, Kind::UiClosure]),
];

struct Sweep {
    /// The type of the value the last call made, if it made one.
    made: std::cell::RefCell<Option<String>>,
    /// The context calls run in: one for all, replaced after a panic.
    ctx: std::cell::RefCell<(egui::Context, usize)>,
    c: Closures,
    backend: EguiBackend,
    pool: Vec<Kind>,
    ctors: Vec<NodeCtor>,
    values: Vec<Recv>,
    /// Bad values run so far: picks the context and the partner.
    round: std::cell::Cell<usize>,
    /// How many times to make the call with the bad value.
    repeats: std::cell::Cell<usize>,
    /// Calls that follow a bad one, in turn (with good arguments).
    partners: Vec<(Target, Vec<Kind>)>,
}

/// Runs `f` in context `k`: the `ui` itself, each other layout direction, a wrapping layout, a
/// grid, or a floating container.
fn in_context(k: usize, ui: &mut egui::Ui, f: &mut dyn FnMut(&mut egui::Ui)) {
    use egui::{Align, Layout};
    match k {
        0 => f(ui),
        1 => {
            ui.with_layout(Layout::bottom_up(Align::Min), |ui| f(ui));
        }
        2 => {
            ui.with_layout(Layout::left_to_right(Align::Min), |ui| f(ui));
        }
        3 => {
            ui.with_layout(Layout::right_to_left(Align::Min), |ui| f(ui));
        }
        4 => {
            ui.with_layout(
                Layout::left_to_right(Align::Min).with_main_wrap(true),
                |ui| f(ui),
            );
        }
        5 => {
            egui::Grid::new("sweep grid").show(ui, |ui| f(ui));
        }
        WINDOW => {
            egui::Window::new("sweep window").show(ui.ctx(), |ui| f(ui));
        }
        _ => {
            egui::Area::new(egui::Id::unique("sweep area")).show(ui.ctx(), |ui| f(ui));
        }
    }
}

/// The first context that is a floating container.
const WINDOW: usize = 6;

/// The number of contexts of [`in_context`].
const CONTEXTS: usize = 8;

/// The longest a call and its frames may take: nothing here takes a second in a debug build,
/// and what stalls takes minutes, so slow CI machines have room.
const STALL: Duration = Duration::from_secs(30);

/// The receiver of a value method.
#[derive(Clone, Debug)]
enum Recv {
    /// The value a call makes.
    Made(Target, Vec<Kind>),
    /// A sample value (a `Response`, a `Context`, a constant).
    Sample(Kind),
}

/// The outcome of one call.
enum Outcome {
    Ok,
    Err(String),
    Panic(String),
}

impl Sweep {
    /// Calls `target` with `args` in a fresh context, over two frames; the first frame's
    /// result.
    fn call(&self, target: Target, args: &[Kind], bad_at: Option<(usize, &R)>) -> Outcome {
        // Probing needs one frame; a bad value runs two (a window shows its contents from
        // its second frame).
        let frames = if bad_at.is_some() { 2 } else { 1 };
        let round = self.round.get();
        let (context, repeats, partner) = match bad_at {
            Some(_) => {
                self.round.set(round + 1);
                let partner = (!self.partners.is_empty())
                    .then(|| self.partners[(round * 7919) % self.partners.len()].clone());
                (round % CONTEXTS, self.repeats.get(), partner)
            }
            None => (0, 1, None),
        };
        let (ctx, start) = self.ctx.borrow().clone();
        *self.made.borrow_mut() = None;
        let mut first: Option<Result<(), String>> = None;
        let run = catch_unwind(AssertUnwindSafe(|| {
            for frame in 0..frames {
                let out = ctx.run_ui(common::input(start + frame, vec![]), |ui| {
                    let response = ui.label("sample");
                    let ectx = ui.ctx().clone();
                    in_context(context, ui, &mut |ui| {
                        let mut cx = ();
                        let mut c = Ctx {
                            window: Some(ui),
                            cx: &mut cx,
                            backend: &self.backend,
                        };
                        let mut r = Ok(RtVal::Data(HotVal::Unit));
                        for _ in 0..repeats {
                            let mut vals = self.args(args, bad_at, &mut c, &ectx, &response);
                            r = self.make(target, &mut vals, &mut c, &ectx, &response);
                            if r.is_err() {
                                break;
                            }
                        }
                        // What the bridge does where a view or a closure of one ends in an
                        // error.
                        let repair = |c: &mut Ctx<'_, EguiBackend>| {
                            hot_repair_ui(c.window.as_deref_mut().expect("set above"));
                        };
                        if r.is_err() {
                            repair(&mut c);
                        }
                        if first.is_none() {
                            if let Ok(RtVal::Data(HotVal::Opaque(o))) = &r {
                                *self.made.borrow_mut() = Some(o.type_name().to_string());
                            }
                            first = Some(r.as_ref().map(|_| ()).map_err(|e| e.clone()));
                        }
                        if bad_at.is_some() {
                            // The run would stop at an error; the follow-ups run anyway, as
                            // the next guest call or the host's next widget would.
                            if let Some((t, kinds)) = &partner {
                                let mut vals = self.args(kinds, None, &mut c, &ectx, &response);
                                if self.make(*t, &mut vals, &mut c, &ectx, &response).is_err() {
                                    repair(&mut c);
                                }
                            }
                            let text = vec![RtVal::Data(HotVal::str("after"))];
                            let _ = hot_ui_method(UiM::Label, text, &mut c);
                        }
                    });
                    if bad_at.is_some() {
                        ui.label("host after");
                        ui.horizontal_wrapped(|ui| {
                            ui.label("host wrapped");
                        });
                    }
                });
                common::frame_text_cheap(out);
            }
            if bad_at.is_some() && context >= WINDOW {
                // The call is fixed: the container shows again.
                let mut shown = false;
                for frame in 0..2 {
                    let out = ctx.run_ui(common::input(start + frames + frame, vec![]), |ui| {
                        in_context(context, ui, &mut |ui| {
                            ui.label("GOOD");
                        });
                    });
                    shown = common::painted_texts(&out.shapes)
                        .iter()
                        .any(|(t, r)| t == "GOOD" && !r.any_nan());
                    common::frame_text_cheap(out);
                }
                assert!(shown, "the host's floating container is lost");
            }
        }));
        *self.ctx.borrow_mut() = if run.is_err() {
            // A pass that panicked leaves the context mid-frame.
            (egui::Context::default(), 0)
        } else {
            (ctx, start + frames + 2)
        };
        match run {
            Err(p) => Outcome::Panic(
                p.downcast_ref::<String>()
                    .cloned()
                    .or_else(|| p.downcast_ref::<&str>().map(|s| s.to_string()))
                    .unwrap_or_default(),
            ),
            Ok(()) => match first {
                Some(Ok(())) => Outcome::Ok,
                Some(Err(e)) => Outcome::Err(e),
                None => Outcome::Err("did not run".into()),
            },
        }
    }

    /// The values of `kinds`, the one at `bad_at` replaced.
    fn args(
        &self,
        kinds: &[Kind],
        bad_at: Option<(usize, &R)>,
        c: &mut Ctx<'_, EguiBackend>,
        ectx: &egui::Context,
        response: &egui::Response,
    ) -> Vec<R> {
        kinds
            .iter()
            .enumerate()
            .map(|(i, k)| match bad_at {
                Some((at, v)) if at == i => v.try_clone().expect("clonable"),
                _ if *k == Kind::Node => {
                    let text = [RtVal::Data(HotVal::str("x"))];
                    // Refused once the `ui` is broken.
                    hot_call_fn(FnM::LabelNew, &text[..], c).unwrap_or(RtVal::Data(HotVal::Unit))
                }
                _ => good(*k, &self.c, ectx, response),
            })
            .collect()
    }

    /// Calls `target`; its value.
    fn make(
        &self,
        target: Target,
        vals: &mut Vec<R>,
        c: &mut Ctx<'_, EguiBackend>,
        ectx: &egui::Context,
        response: &egui::Response,
    ) -> Result<R, String> {
        let unit = || RtVal::Data(HotVal::Unit);
        match target {
            Target::Ui(m) => hot_ui_method(m, std::mem::take(vals), c),
            Target::Fn(f) => hot_call_fn(f, &vals[..], c),
            Target::Value(i, name) => {
                let recv = match &self.values[i] {
                    Recv::Made(t, a) => {
                        let mut made = self.args(a, None, c, ectx, response);
                        self.make(*t, &mut made, c, ectx, response)?
                    }
                    Recv::Sample(k) => good(*k, &self.c, ectx, response),
                };
                let RtVal::Data(HotVal::Opaque(recv)) = recv else {
                    return Err("not a value".into());
                };
                if let Some(v) = hot_response_method(&recv, name, &vals[..], c)? {
                    return Ok(v);
                }
                match hot_value_method(&recv, name, &vals[..], c)? {
                    Some(v) => Ok(v),
                    None => Err(format!("unknown method `.{name}()`")),
                }
            }
            Target::Node(i, m) => {
                let ctor = &self.ctors[i];
                let made: Vec<R> = ctor
                    .args
                    .iter()
                    .map(|k| good(*k, &self.c, ectx, response))
                    .collect();
                let RtVal::Node(mut node) = hot_call_fn(ctor.f, &made[..], c)? else {
                    return Err("not a node".into());
                };
                if let Some(m) = m {
                    match hot_node_call(&mut node, m, m.name(), &mut Args::from_vals(vals), c)? {
                        NodeCall::Applied => {}
                        NodeCall::Value(v) => return Ok(v),
                        _ => return Err("declined".into()),
                    }
                }
                self.finish(node, ctor.finish, c, ectx, response)
                    .map(|_| unit())
            }
        }
    }

    fn finish(
        &self,
        mut node: egui_demo::hot_egui::EguiNode,
        finish: Finish,
        c: &mut Ctx<'_, EguiBackend>,
        ectx: &egui::Context,
        response: &egui::Response,
    ) -> Result<(), String> {
        match finish {
            Finish::Nothing => Ok(()),
            Finish::Add => hot_ui_method(UiM::Add, vec![RtVal::Node(node)], c).map(|_| ()),
            Finish::Method(m, kinds) => {
                let mut vals: Vec<R> = kinds
                    .iter()
                    .map(|k| good(*k, &self.c, ectx, response))
                    .collect();
                hot_node_call(&mut node, m, m.name(), &mut Args::from_vals(&mut vals), c)
                    .map(|_| ())
            }
        }
    }

    /// The arity `target` asks for, from its "takes N argument(s)" error.
    fn arity(&self, target: Target) -> Option<usize> {
        if let Target::Node(_, Some(m)) = target
            && let Some(n) = hot_node_arity(m)
        {
            return Some(n);
        }
        for n in 0..=4 {
            let args = vec![Kind::Float; n];
            match self.call(target, &args, None) {
                Outcome::Err(e) if is_arity_error(&e) => {
                    if let Some(k) = stated_arity(&e) {
                        return Some(k);
                    }
                }
                _ => return Some(n),
            }
        }
        None
    }

    /// Arguments `target` accepts: each error names an argument, whose kind moves on to the
    /// next one of the pool, until the call works.
    fn probe(&self, target: Target) -> Option<Vec<Kind>> {
        let n = self.arity(target)?;
        let mut at = vec![0usize; n];
        let trace = std::env::var("SWEEP_TRACE").is_ok_and(|t| format!("{target:?}").contains(&t));
        for _ in 0..n * self.pool.len() + 1 {
            let kinds: Vec<Kind> = at.iter().map(|i| self.pool[*i]).collect();
            let e = match self.call(target, &kinds, None) {
                Outcome::Ok => {
                    if trace {
                        println!("  ok {kinds:?}");
                    }
                    return Some(kinds);
                }
                Outcome::Panic(p) => panic!("{target:?} panicked on good values: {p}"),
                Outcome::Err(e) => e,
            };
            if e.starts_with("unknown method") {
                return None;
            }
            let pos = named_argument(&e).filter(|p| *p < n).or_else(|| {
                if e.contains(" edits `&mut") {
                    // A place of the wrong type names no argument: the first place.
                    kinds.iter().position(|k| k.is_place())
                } else {
                    // A closure's error (`must return`, ...) names no argument either.
                    kinds.iter().rposition(|k| {
                        matches!(k, Kind::UiClosure | Kind::IndexClosure | Kind::NoArgClosure)
                    })
                }
            });
            let Some(pos) = pos else {
                if std::env::var("SWEEP_DEBUG").is_ok() {
                    println!("{target:?} {kinds:?}: {e}");
                }
                return None;
            };
            if trace {
                println!("  {kinds:?}: {e}");
            }
            at[pos] += 1;
            if at[pos] == self.pool.len() {
                if std::env::var("SWEEP_DEBUG").is_ok() {
                    println!("{target:?} @{pos}: {e}");
                }
                return None;
            }
        }
        None
    }
}

fn is_arity_error(e: &str) -> bool {
    e.contains("argument(s), got") || e.contains("but got") && e.contains("argument(s)")
}

fn stated_arity(e: &str) -> Option<usize> {
    let at = e.find(" takes ")? + " takes ".len();
    e[at..].split_whitespace().next()?.parse().ok()
}

/// The argument an error names (`as argument 2`), counted from 0.
fn named_argument(e: &str) -> Option<usize> {
    let at = e.find("argument ")? + "argument ".len();
    let n: usize = e[at..]
        .chars()
        .take_while(char::is_ascii_digit)
        .collect::<String>()
        .parse()
        .ok()?;
    n.checked_sub(1)
}

/// Every callable, probed; the bad values fed to each numeric parameter. Collects the
/// panics and stalls.
#[test]
#[cfg_attr(
    feature = "hot-ui",
    ignore = "slow, and the same without the `hot-ui` feature, where it runs"
)]
fn bad_numbers_never_panic_the_host() {
    let begun = Instant::now();
    let mut s = Sweep {
        made: std::cell::RefCell::new(None),
        ctx: std::cell::RefCell::new((egui::Context::default(), 0)),
        c: closures(),
        backend: EguiBackend::current(),
        pool: pool(),
        ctors: Vec::new(),
        values: vec![Recv::Sample(Kind::Response), Recv::Sample(Kind::Context)],
        round: std::cell::Cell::new(0),
        repeats: std::cell::Cell::new(1),
        partners: Vec::new(),
    };
    let mut targets: Vec<(String, Target)> = Vec::new();
    for m in UiM::ALL {
        targets.push((format!("ui.{}", m.name()), Target::Ui(*m)));
    }
    for f in FnM::ALL {
        targets.push((f.name().to_string(), Target::Fn(*f)));
    }
    let mut probed: Vec<(String, Target, Vec<Kind>)> = Vec::new();
    let mut unreached: BTreeSet<String> = BTreeSet::new();
    for (name, t) in &targets {
        match s.probe(*t) {
            Some(kinds) => probed.push((name.clone(), *t, kinds)),
            None => {
                unreached.insert(name.clone());
            }
        }
    }
    // The constructors of nodes found above, each with a way to show its node. A
    // constructor that takes a place reads it only when the node is shown: try each place.
    let places: Vec<Kind> = s.pool.iter().copied().filter(|k| k.is_place()).collect();
    for (_, t, kinds) in &probed {
        let Target::Fn(f) = t else { continue };
        if matches!(f, FnM::HotState | FnM::SetHotState) {
            continue;
        }
        let ctx = egui::Context::default();
        let mut is_node = false;
        let out = ctx.run_ui(common::input(0, vec![]), |ui| {
            let response = ui.label("sample");
            let ectx = ui.ctx().clone();
            let mut cx = ();
            let mut c = Ctx {
                window: Some(ui),
                cx: &mut cx,
                backend: &s.backend,
            };
            let vals = s.args(kinds, None, &mut c, &ectx, &response);
            is_node = matches!(hot_call_fn(*f, &vals[..], &mut c), Ok(RtVal::Node(_)));
        });
        common::frame_text_cheap(out);
        if !is_node {
            continue;
        }
        let place_at = kinds.iter().position(|k| k.is_place());
        let variants: Vec<Vec<Kind>> = match place_at {
            Some(at) => places
                .iter()
                .map(|p| {
                    let mut k = kinds.clone();
                    k[at] = *p;
                    k
                })
                .collect(),
            None => vec![kinds.clone()],
        };
        let i = s.ctors.len();
        s.ctors.push(NodeCtor {
            f: *f,
            args: kinds.clone(),
            finish: Finish::Nothing,
        });
        'found: for args in variants {
            for fin in FINISHERS {
                s.ctors[i].args = args.clone();
                s.ctors[i].finish = *fin;
                if matches!(s.call(Target::Node(i, None), &[], None), Outcome::Ok) {
                    break 'found;
                }
            }
            s.ctors[i].args = kinds.clone();
            s.ctors[i].finish = Finish::Nothing;
        }
    }
    // Builder methods on every node kind.
    for m in NodeM::ALL {
        let mut any = false;
        for i in 0..s.ctors.len() {
            let t = Target::Node(i, Some(*m));
            if let Some(kinds) = s.probe(t) {
                probed.push((format!("{:?}.{}", s.ctors[i].f, m.name()), t, kinds));
                any = true;
            }
        }
        if !any {
            unreached.insert(format!(".{}", m.name()));
        }
    }
    // Value methods on a value of each type a call makes, and on the constants.
    let mut types = BTreeSet::new();
    for (_, t, kinds) in &probed {
        let made = match s.call(*t, kinds, None) {
            Outcome::Ok => s.made.borrow_mut().take(),
            _ => None,
        };
        if let Some(ty) = made
            && types.insert(ty)
        {
            s.values.push(Recv::Made(*t, kinds.clone()));
        }
    }
    for k in &s.pool {
        if let Kind::Path(_) = k {
            s.values.push(Recv::Sample(*k));
        }
    }
    let value_names: Vec<&'static str> = ValM::NAMES
        .iter()
        .chain(RespM::NAMES.iter())
        .copied()
        .collect();
    for name in value_names {
        let mut any = false;
        for i in 0..s.values.len() {
            let t = Target::Value(i, name);
            if let Some(kinds) = s.probe(t) {
                probed.push((format!("{:?}.{name}", s.values[i]), t, kinds));
                any = true;
            }
        }
        if !any {
            unreached.insert(format!("value .{name}"));
        }
    }

    // The sweep.
    let probing = begun.elapsed();
    s.partners = probed
        .iter()
        .filter(|(name, _, _)| name.starts_with("ui."))
        .map(|(_, t, kinds)| (*t, kinds.clone()))
        .collect();
    let mut failures = Vec::new();
    let mut fed = 0;
    for (name, t, kinds) in &probed {
        for (pos, k) in kinds.iter().enumerate() {
            for (label, v) in bad(*k) {
                fed += 1;
                s.repeats.set(if label.contains("6e7") { 8 } else { 1 });
                let start = Instant::now();
                let outcome = s.call(*t, kinds, Some((pos, &v)));
                let took = start.elapsed();
                if let Outcome::Panic(p) = outcome {
                    failures.push(format!(
                        "{name}: argument {} = {label}: panic: {}",
                        pos + 1,
                        p.lines().next().unwrap_or("")
                    ));
                } else if took > STALL {
                    failures.push(format!(
                        "{name}: argument {} = {label}: took {took:?}",
                        pos + 1
                    ));
                }
            }
        }
    }
    let explained: BTreeSet<String> = NOT_SWEPT.iter().map(|(n, _)| n.to_string()).collect();
    let unexplained: Vec<&String> = unreached.difference(&explained).collect();
    println!(
        "swept {} callables, {fed} bad values in {:?} (found in {probing:?}); unreached: {unreached:?}",
        probed.len(),
        begun.elapsed()
    );
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
    assert!(
        unexplained.is_empty(),
        "not swept and not in NOT_SWEPT: {unexplained:?}"
    );
}
