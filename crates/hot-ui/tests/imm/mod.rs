//! A small immediate-mode backend for tests, shaped like egui: widgets are methods of the `ui`
//! (the window) that read and write the guest's `&mut` places while they run, a constructor
//! that takes a `&mut` place returns a widget that a later `ui.add(..)` writes through, and
//! `ui.group(|ui| ..)` runs its closure at once through `Ctx::call_closure`.
//!
//! - `ui.checkbox(&mut bool, &str) -> bool`: flips the bool; returns true.
//! - `ui.text(&mut String)`: appends `+`.
//! - `Knob::new(&mut f64)`: a widget with `.step(f64)` (1.0 unless set); `ui.add(knob)` adds the
//!   step to the place.
//! - `knob.also(&mut i64)`: sets the place to 42 at once.
//! - `ui.group(|ui| ..)`: calls the closure with the `ui`, returns what it returns.
//! - `ui.label(&str)`: logs the text.
//! - `bump(&mut i64)` (a host table function): adds one.
//! - `ui.edit(|v| ..)`: calls the closure with a place of its own holding 1 and logs what the
//!   closure left in it.
//! - `ui.scope(|ui| ..)`: runs the closure at once as part of the run
//!   (`Ctx::call_closure_in_run`) and passes its error on; `ui.scope_quiet(|ui| ..)` does the
//!   same but drops the error and returns `()`.
//! - Backend paths: `kit::Color::RED` and `Color::RED` (the text `"red"`), and the function
//!   `kit::scale(f64)` (twice its argument), which `known_fns` lists; `kit::Knob::new` is
//!   `Knob::new`.
//! - The window is named `Ui` in messages, and only its own methods are near misses.
//! - `vec2(x, y)` (a host table function): an opaque `V2` that prints with its `Debug`
//!   (`[x y]`); `size(w, h)` an opaque `Size` that prints with `Debug` and `Display` (`wxh`);
//!   `blob()` an opaque value that does not print.
//! - `bounds(range)` (a host table function) and `ui.bounds(range)`: the range's bounds as
//!   text, `start end inclusive`.

#![allow(dead_code)]

use std::rc::Rc;

use hot_ui::{Ctx, HostTable, HotDiagnostic, HotPlace, HotVal, LocalStateHandle, RtVal, UiBackend};

/// The `ui`: what the widgets logged.
#[derive(Default)]
pub struct Ui {
    pub log: Vec<String>,
}

/// A widget holding a `&mut f64` of guest code.
pub struct Knob {
    pub place: HotPlace,
    pub step: f64,
}

#[derive(Clone)]
pub struct Imm(Rc<HostTable<Imm>>);

impl Imm {
    pub fn new() -> Self {
        let mut t = HostTable::new();
        t.register_fn("bump", |args, _ctx| {
            let p = args
                .first()
                .and_then(RtVal::as_place)
                .ok_or("`bump` expects `&mut i64`")?;
            let n = p.get().as_int().ok_or("`bump` expects an integer")?;
            p.set(HotVal::Int(n + 1));
            Ok(RtVal::Data(HotVal::Unit))
        });
        t.register_fn("vec2", |args, _ctx| {
            let f = |i: usize| args.get(i).and_then(RtVal::as_f64).unwrap_or(0.0);
            Ok(RtVal::Data(HotVal::opaque_debug(V2(f(0), f(1)))))
        });
        t.register_fn("size", |args, _ctx| {
            let f = |i: usize| args.get(i).and_then(RtVal::as_f64).unwrap_or(0.0);
            Ok(RtVal::Data(HotVal::opaque_display(Size(f(0), f(1)))))
        });
        t.register_fn("blob", |_args, _ctx| {
            Ok(RtVal::Data(HotVal::opaque(V2(0.0, 0.0))))
        });
        t.register_fn("bounds", |args, _ctx| {
            Ok(RtVal::Data(HotVal::str(bounds(args.first())?)))
        });
        Imm(Rc::new(t))
    }
}

/// A host value that prints with its `Debug`.
#[derive(Clone, Copy)]
pub struct V2(pub f64, pub f64);

impl std::fmt::Debug for V2 {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "[{:?} {:?}]", self.0, self.1)
    }
}

/// A host value that prints with its `Debug` and its `Display`.
#[derive(Clone, Copy, Debug)]
pub struct Size(pub f64, pub f64);

impl std::fmt::Display for Size {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}x{}", self.0, self.1)
    }
}

/// `start end inclusive` of a range argument.
pub fn bounds(v: Option<&RtVal<Imm>>) -> Result<String, String> {
    let (s, e, inc) = v
        .and_then(RtVal::as_hot)
        .and_then(HotVal::as_range)
        .ok_or("`bounds` expects a range")?;
    Ok(format!("{s:?} {e:?} {inc}"))
}

fn place(args: &[RtVal<Imm>], i: usize, what: &str) -> Result<HotPlace, String> {
    args.get(i)
        .and_then(RtVal::as_place)
        .cloned()
        .ok_or_else(|| format!("{what} expects a `&mut` place"))
}

impl UiBackend for Imm {
    type Window = Ui;
    type Cx = ();
    type Node = Knob;
    type Element = String;
    type State = ();

    fn host(&self) -> &HostTable<Self> {
        &self.0
    }

    fn call_fn(
        &self,
        path: &[String],
        args: Vec<RtVal<Self>>,
        _ctx: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        match path {
            [kit, f] if kit == "kit" && f == "scale" => Ok(Some(RtVal::Data(HotVal::Float(
                2.0 * args
                    .first()
                    .and_then(RtVal::as_f64)
                    .ok_or("`scale` expects f64")?,
            )))),
            [k, n] | [_, k, n] if k == "Knob" && n == "new" => Ok(Some(RtVal::Node(Knob {
                place: place(&args, 0, "`Knob::new`")?,
                step: 1.0,
            }))),
            _ => Ok(None),
        }
    }

    fn node_method(
        &self,
        mut node: Knob,
        method: &str,
        args: Vec<RtVal<Self>>,
        _ctx: &mut Ctx<'_, Self>,
    ) -> Result<RtVal<Self>, String> {
        match method {
            // Writes 42 to its argument at once.
            "also" => {
                place(&args, 0, "`also`")?.set(HotVal::Int(42));
                Ok(RtVal::Node(node))
            }
            "step" => {
                node.step = args
                    .first()
                    .and_then(RtVal::as_f64)
                    .ok_or("`step` expects f64")?;
                Ok(RtVal::Node(node))
            }
            _ => Err(format!("unknown method `.{method}()` on Knob")),
        }
    }

    fn value_method(
        &self,
        _: &HotVal,
        _: &str,
        _: Vec<RtVal<Self>>,
        _: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        Ok(None)
    }

    fn window_method(
        &self,
        method: &str,
        mut args: Vec<RtVal<Self>>,
        ctx: &mut Ctx<'_, Self>,
    ) -> Result<Option<RtVal<Self>>, String> {
        let unit = Ok(Some(RtVal::Data(HotVal::Unit)));
        match method {
            "checkbox" => {
                let p = place(&args, 0, "`checkbox`")?;
                let label = args
                    .get(1)
                    .and_then(RtVal::as_str)
                    .unwrap_or("")
                    .to_string();
                let on = p.get().as_bool().ok_or("`checkbox` expects `&mut bool`")?;
                p.set(HotVal::Bool(!on));
                if let Some(ui) = ctx.window.as_deref_mut() {
                    ui.log.push(format!("checkbox {label}"));
                }
                Ok(Some(RtVal::Data(HotVal::Bool(true))))
            }
            "text" => {
                let p = place(&args, 0, "`text`")?;
                let s = p
                    .get()
                    .as_str()
                    .ok_or("`text` expects `&mut String`")?
                    .to_string();
                p.set(HotVal::str(format!("{s}+")));
                unit
            }
            "add" => {
                let Some(RtVal::Node(knob)) = args.pop() else {
                    return Err("`add` expects a widget".into());
                };
                // A knob over an integer counts by one.
                if let HotVal::Int(n) = knob.place.get() {
                    knob.place.set(HotVal::Int(n + 1));
                    return unit;
                }
                let v = knob.place.get().as_float().ok_or("a knob holds a number")?;
                knob.place.set(HotVal::Float(v + knob.step));
                unit
            }
            // Adds one to the `&mut i64` it is given.
            "inc" => {
                let p = place(&args, 0, "`inc`")?;
                let n = p.get().as_int().ok_or("`inc` expects `&mut i64`")?;
                p.set(HotVal::Int(n + 1));
                unit
            }
            "group" => {
                let Some(RtVal::Closure(c)) = args.pop() else {
                    return Err("`group` expects a closure".into());
                };
                ctx.call_closure(&c, vec![RtVal::Window]).map(Some)
            }
            "scope" | "scope_quiet" => {
                let Some(RtVal::Closure(c)) = args.pop() else {
                    return Err("`scope` expects a closure".into());
                };
                let out = ctx.call_closure_in_run(&c, vec![RtVal::Window]);
                if method == "scope_quiet" {
                    return unit;
                }
                out.map(Some)
            }
            "bounds" => Ok(Some(RtVal::Data(HotVal::str(bounds(args.first())?)))),
            "label" => {
                let text = args
                    .first()
                    .and_then(RtVal::as_str)
                    .unwrap_or("")
                    .to_string();
                if let Some(ui) = ctx.window.as_deref_mut() {
                    ui.log.push(text);
                }
                unit
            }
            "give" => {
                // `ui.give(value, |v| ..)`: runs the closure in the run on a value (no place).
                let Some(RtVal::Closure(c)) = args.pop() else {
                    return Err("`give` expects a value and a closure".into());
                };
                let v = args.pop().ok_or("`give` expects a value and a closure")?;
                ctx.call_closure_in_run(&c, vec![v]).map(Some)
            }
            "edit" | "edit_in_run" => {
                let Some(RtVal::Closure(c)) = args.pop() else {
                    return Err("`edit` expects a closure".into());
                };
                let p = HotPlace::new(HotVal::Int(1));
                if method == "edit" {
                    ctx.call_closure(&c, vec![RtVal::MutRef(p.clone())])?;
                } else {
                    ctx.call_closure_in_run(&c, vec![RtVal::MutRef(p.clone())])?;
                }
                if let Some(ui) = ctx.window.as_deref_mut() {
                    ui.log.push(format!("edited {:?}", p.get()));
                }
                unit
            }
            _ => Ok(None),
        }
    }

    fn into_element(&self, v: RtVal<Self>, _: &mut Ctx<'_, Self>) -> Result<String, String> {
        Ok(format!("{:?}", v.as_hot()))
    }

    fn empty_element(&self, _: &mut Ctx<'_, Self>) -> String {
        String::new()
    }

    fn use_keyed_state(&self, _: &LocalStateHandle, _: HotVal, _: &mut Ctx<'_, Self>) {}

    fn read_state(&self, _: &(), _: &mut Ctx<'_, Self>) -> HotVal {
        HotVal::Unit
    }

    fn write_state(&self, _: &(), _: HotVal, _: bool, _: &mut Ctx<'_, Self>) {}

    fn error_element(&self, d: &HotDiagnostic, _: &mut Ctx<'_, Self>) -> String {
        d.one_line()
    }

    fn path_value(&self, path: &[String]) -> Option<RtVal<Self>> {
        let p: Vec<&str> = path.iter().map(String::as_str).collect();
        match p.as_slice() {
            ["kit", "Color", "RED"] | ["Color", "RED"] => Some(RtVal::Data(HotVal::str("red"))),
            _ => None,
        }
    }

    fn window_type_name(&self) -> &'static str {
        "Ui"
    }

    fn known_window_methods(&self) -> Option<Vec<&'static str>> {
        Some(vec![
            "checkbox",
            "text",
            "add",
            "group",
            "label",
            "edit",
            "scope",
            "scope_quiet",
            "bounds",
            "inc",
            "edit_in_run",
            "give",
        ])
    }

    fn known_fns(&self) -> Vec<&'static str> {
        vec!["kit::scale", "Knob::new", "kit::Knob::new"]
    }

    fn known_methods(&self) -> Vec<&'static str> {
        vec!["checkbox", "text", "add", "group", "label", "edit", "step"]
    }
}
