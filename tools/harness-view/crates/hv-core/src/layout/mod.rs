//! Graph layout: Flow and Force arrangements, the visible set, trace and clusters (ADR 0007). A stub of the skeleton slice; slice A1 owns this file and fills it in
//! (IMPLEMENTATION.md section 3.2). The types below exist so `view::Env` and `view::Feed` can
//! name them today; A1 may change their insides freely.

/// The part of the graph canvas on screen, in layout coordinates, and its zoom.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct Viewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub zoom: f32,
}
