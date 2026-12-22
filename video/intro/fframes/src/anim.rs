//! One easing family, one exit curve. Nothing else.

/// cubic-bezier(x1, y1, x2, y2), solved for x the way a browser solves a CSS timing function.
fn bezier(x1: f32, y1: f32, x2: f32, y2: f32, x: f32) -> f32 {
    let (cx, bx, ax) = (
        3.0 * x1,
        3.0 * (x2 - x1) - 3.0 * x1,
        1.0 - 3.0 * x1 - (3.0 * (x2 - x1) - 3.0 * x1),
    );
    let (cy, by, ay) = (
        3.0 * y1,
        3.0 * (y2 - y1) - 3.0 * y1,
        1.0 - 3.0 * y1 - (3.0 * (y2 - y1) - 3.0 * y1),
    );
    let sx = |t: f32| ((ax * t + bx) * t + cx) * t;
    let sy = |t: f32| ((ay * t + by) * t + cy) * t;
    let dx = |t: f32| (3.0 * ax * t + 2.0 * bx) * t + cx;
    // Newton first, bisection if it does not settle.
    let mut t = x;
    for _ in 0..8 {
        let e = sx(t) - x;
        if e.abs() < 1e-6 {
            return sy(t);
        }
        let d = dx(t);
        if d.abs() < 1e-6 {
            break;
        }
        t -= e / d;
    }
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    t = x;
    for _ in 0..40 {
        let v = sx(t);
        if (v - x).abs() < 1e-6 {
            break;
        }
        if v < x {
            lo = t;
        } else {
            hi = t;
        }
        t = (lo + hi) / 2.0;
    }
    sy(t)
}

/// Linear map of `t` from [a, b] to [from, to], clamped at both ends.
pub fn lerp_clamped(t: f32, a: f32, b: f32, from: f32, to: f32) -> f32 {
    if b <= a {
        return if t < a { from } else { to };
    }
    let k = ((t - a) / (b - a)).clamp(0.0, 1.0);
    from + (to - from) * k
}

/// 0 -> 1 between seconds a and a+dur, eased out and clamped.
pub fn ramp(t: f32, a: f32, dur: f32) -> f32 {
    let k = lerp_clamped(t, a, a + dur, 0.0, 1.0);
    if k <= 0.0 {
        0.0
    } else if k >= 1.0 {
        1.0
    } else {
        bezier(0.22, 1.0, 0.36, 1.0, k)
    }
}

/// The standard entrance: fade plus a short rise. Returns (opacity, translateY).
pub fn enter(t: f32, a: f32, dur: f32, dist: f32) -> (f32, f32) {
    let k = ramp(t, a, dur);
    (k, (1.0 - k) * dist)
}
