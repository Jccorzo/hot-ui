//! [`HotCallback`]: how a view reports what the user did, as a typed action, without holding
//! a reference to its owner.

use std::any::Any;
use std::fmt;
use std::rc::Rc;

use crate::value::{HotAction, HotVal};

type CallbackFn<A, W, C> = Rc<dyn Fn(A, &mut W, &mut C)>;
type ErasedCallbackFn<W, C> = Rc<dyn Fn(&HotVal, &mut W, &mut C) -> Result<(), String>>;

/// A callback taking an action `A` with the host's window `W` and context `C`
/// (for GPUI: `HotCallback<A, Window, App>`). Cheap to clone.
///
/// Build it from a weak handle to the owner so the closure is `'static` and never re-enters the
/// entity being rendered:
///
/// ```ignore
/// let view = cx.weak_entity();
/// let on_action = UiCallback::new(move |action, window, cx| {
///     let _ = view.update(cx, |this, cx| this.handle(action, window, cx));
/// });
/// ```
pub struct HotCallback<A, W: ?Sized, C: ?Sized> {
    f: CallbackFn<A, W, C>,
}

impl<A, W: ?Sized, C: ?Sized> Clone for HotCallback<A, W, C> {
    fn clone(&self) -> Self {
        HotCallback { f: self.f.clone() }
    }
}

impl<A, W: ?Sized, C: ?Sized> fmt::Debug for HotCallback<A, W, C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "HotCallback<{}>", std::any::type_name::<A>())
    }
}

impl<A, W: ?Sized, C: ?Sized> HotCallback<A, W, C> {
    /// A callback running `f`.
    pub fn new(f: impl Fn(A, &mut W, &mut C) + 'static) -> Self {
        HotCallback { f: Rc::new(f) }
    }

    /// A callback that ignores every action.
    pub fn noop() -> Self
    where
        A: 'static,
    {
        HotCallback::new(|_, _, _| {})
    }

    /// Reports `action`.
    pub fn emit(&self, action: A, window: &mut W, cx: &mut C) {
        (self.f)(action, window, cx)
    }
}

impl<A: HotAction + 'static, W: ?Sized + 'static, C: ?Sized + 'static> HotCallback<A, W, C> {
    /// The callback taking interpreted actions: converts each with [`HotAction`] first.
    pub fn erase(&self) -> ErasedCallback<W, C> {
        let f = self.f.clone();
        ErasedCallback {
            action_type: std::any::type_name::<A>(),
            f: Rc::new(
                move |v: &HotVal, w: &mut W, c: &mut C| match A::from_hot_action(v) {
                    Some(action) => {
                        f(action, w, c);
                        Ok(())
                    }
                    None => Err(format!(
                        "{} is not a {}",
                        crate::text::preview(v),
                        short_name(std::any::type_name::<A>())
                    )),
                },
            ),
        }
    }
}

/// A [`HotCallback`] whose action type is erased: it takes the interpreted action and converts
/// it, failing with a message when the value is not one of the action's variants.
pub struct ErasedCallback<W: ?Sized, C: ?Sized> {
    action_type: &'static str,
    f: ErasedCallbackFn<W, C>,
}

impl<W: ?Sized, C: ?Sized> Clone for ErasedCallback<W, C> {
    fn clone(&self) -> Self {
        ErasedCallback {
            action_type: self.action_type,
            f: self.f.clone(),
        }
    }
}

impl<W: ?Sized, C: ?Sized> fmt::Debug for ErasedCallback<W, C> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ErasedCallback<{}>", self.action_type)
    }
}

impl<W: ?Sized, C: ?Sized> ErasedCallback<W, C> {
    /// Reports the interpreted `action`.
    pub fn emit(&self, action: &HotVal, window: &mut W, cx: &mut C) -> Result<(), String> {
        (self.f)(action, window, cx)
    }

    /// The Rust type name of the action.
    pub fn action_type(&self) -> &'static str {
        self.action_type
    }
}

/// The erased form of a callback argument, boxed for a backend that knows `W` and `C`
/// (what `#[hot_ui]` passes the interpreter).
#[doc(hidden)]
pub fn erase_callback_any<A: HotAction + 'static, W: 'static, C: 'static>(
    cb: &HotCallback<A, W, C>,
) -> Box<dyn Any> {
    Box::new(cb.erase())
}

fn short_name(full: &str) -> &str {
    let base = full.split('<').next().unwrap_or(full);
    base.rsplit("::").next().unwrap_or(base)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::EnumFields;

    #[derive(Debug, PartialEq)]
    enum Act {
        Inc(i64),
    }

    impl HotAction for Act {
        fn from_hot_action(v: &HotVal) -> Option<Self> {
            match v {
                HotVal::Enum {
                    variant,
                    fields: EnumFields::Tuple(items),
                    ..
                } if &**variant == "Inc" => Some(Act::Inc(items.first()?.as_int()?)),
                _ => None,
            }
        }
        fn to_hot_action(&self) -> HotVal {
            match self {
                Act::Inc(n) => HotVal::Enum {
                    ty: "Act".into(),
                    variant: "Inc".into(),
                    fields: EnumFields::Tuple(vec![HotVal::Int(*n)]),
                },
            }
        }
    }

    #[test]
    fn erased_callback_converts_actions() {
        let cb: HotCallback<Act, Vec<i64>, ()> =
            HotCallback::new(|a, w: &mut Vec<i64>, _: &mut ()| match a {
                Act::Inc(n) => w.push(n),
            });
        let erased = cb.erase();
        let mut log = Vec::new();
        erased
            .emit(&Act::Inc(3).to_hot_action(), &mut log, &mut ())
            .unwrap();
        assert_eq!(log, vec![3]);
        let err = erased.emit(&HotVal::Int(1), &mut log, &mut ()).unwrap_err();
        assert!(err.contains("not a Act"), "{err}");
    }
}
