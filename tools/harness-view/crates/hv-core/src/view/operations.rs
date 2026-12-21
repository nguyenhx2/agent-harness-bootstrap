//! The operations view model. A stub of the skeleton slice; slice B3 fills it in
//! (IMPLEMENTATION.md section 6). Owned by B3: add `Msg` variants, `State` and `View`
//! fields and the four presets here, then set `STUB` to false.

use super::{Env, PageView, Placeholder};
use crate::snapshot::Snapshot;

pub enum Msg {}

#[derive(Debug, Default)]
pub struct State;

#[derive(Debug, Clone, Default)]
pub struct View;

pub struct Page;

impl PageView for Page {
    type State = State;
    type Msg = Msg;
    type View = View;
    const STUB: bool = true;

    fn update(_state: &mut State, msg: Msg, _snap: &Snapshot, _env: &Env) {
        match msg {}
    }

    fn build(_snap: &Snapshot, _state: &State, _env: &Env) -> View {
        View
    }

    fn placeholder(_p: Placeholder) -> View {
        View
    }

    fn presets() -> &'static [(&'static str, fn() -> View)] {
        &[]
    }
}
