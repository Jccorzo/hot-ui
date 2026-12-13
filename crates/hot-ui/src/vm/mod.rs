//! The bytecode VM.
use crate::backend::{HotClosure, RtVal, UiBackend};
/// x
pub(crate) struct VmClosure<B: UiBackend> {
    _p: std::marker::PhantomData<B>,
}
impl<B: UiBackend> VmClosure<B> {
    pub(crate) fn arity(&self) -> usize {
        0
    }
}
pub(crate) fn call_closure<B: UiBackend>(
    _backend: &B,
    _closure: &HotClosure<B>,
    _args: Vec<RtVal<B>>,
    _window: Option<&mut B::Window>,
    _cx: &mut B::Cx,
) -> Result<RtVal<B>, String> {
    Err("todo".into())
}
