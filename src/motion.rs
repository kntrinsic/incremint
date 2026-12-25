use std::f64::consts::PI;

pub const RELEASE: [f64; 4] = [1.0, 116.0 / 90.0, 135.0 / 90.0, 152.0 / 90.0];
pub const FALL: f64 = 0.18;
pub const PERIOD: f64 = 3.2;
pub const RAIL_Y: f64 = 6.0;
pub const HANG_OFFSET: f64 = 8.0;

pub fn smooth(t: f64, a: f64, b: f64, v0: f64, v1: f64) -> f64 {
    let u = ((t - a) / (b - a)).clamp(0.0, 1.0);
    v0 + (v1 - v0) * u * u * (3.0 - 2.0 * u)
}

fn progress(t: f64, p0: f64, p1: f64) -> f64 {
    let keys = [
        (0.0, p0),
        (0.55, 0.0),
        (RELEASE[0], 0.0),
        (RELEASE[1], 1.0),
        (RELEASE[2], 2.0),
        (RELEASE[3], 3.0),
        (2.36, 3.0),
        (3.05, p1),
    ];
    for w in keys.windows(2) {
        let (a, va) = w[0];
        let (b, vb) = w[1];
        if t <= b {
            return smooth(t, a, b, va, vb);
        }
    }
    p1
}

/// Vertical hook dip during candy release (matching bar_00.json curves).
pub fn release_dip(t: f64) -> f64 {
    let mut dy = 0.0;
    let r0 = RELEASE[0];
    if (0.70..0.94).contains(&t) {
        dy += smooth(t, 0.70, 0.94, 0.0, -0.9);
    } else if (0.94..r0 + 0.03).contains(&t) {
        dy += smooth(t, 0.94, r0 + 0.03, -0.9, 1.7);
    } else if (r0 + 0.03..r0 + 0.16).contains(&t) {
        dy += smooth(t, r0 + 0.03, r0 + 0.16, 1.7, 0.0);
    }
    for &r in &RELEASE[1..] {
        if (r - 0.07..r + 0.03).contains(&t) {
            dy += smooth(t, r - 0.07, r + 0.03, 0.0, 1.7);
        } else if (r + 0.03..r + 0.13).contains(&t) {
            dy += smooth(t, r + 0.03, r + 0.13, 1.7, 0.0);
        }
    }
    dy
}

/// Start free fall at the actual hook dip while keeping the rail fixed.
pub fn release_height(index: usize) -> f64 {
    RAIL_Y + release_dip(RELEASE[index.min(3)]) + HANG_OFFSET
}

/// Horizontal pendulum lag and damped overshoot (matching crane_00.json).
pub fn candy_sway(batch: usize, t: f64) -> f64 {
    if batch == 2 {
        return 0.0;
    }
    let d = if batch % 2 == 0 { 1.0 } else { -1.0 };
    if t < 0.42 {
        -d * 1.4
    } else if t < 0.50 {
        smooth(t, 0.42, 0.50, -d * 1.4, 0.0)
    } else if t < 0.90 {
        let u = t - 0.50;
        d * 1.5 * (-7.0 * u).exp() * (u * 24.0).sin()
    } else {
        0.0
    }
}

/// Gentle idle sway while waiting for the next progress step or click.
pub fn idle_sway(anim_time: f64) -> f64 {
    (anim_time * 2.0 * PI * 0.55).sin() * 0.55
}

pub fn positions(batch: usize, t: f64, width: f64, gap: f64, rail_y: f64) -> [(f64, f64); 4] {
    let d = if batch % 2 == 0 { 1.0 } else { -1.0 };
    let cx = (width as usize / 2) as f64;
    let off = (cx + 8.0) / gap;
    let top = batch == 2;
    let p = progress(t, if top { 0.0 } else { -off }, if top { 3.0 } else { 3.0 + off });
    let mut y = if top {
        let mut ty = smooth(t, 0.0, 0.55, -14.0, rail_y);
        if t >= 2.36 {
            ty = smooth(t, 2.36, 3.05, rail_y, -14.0);
        }
        ty
    } else {
        rail_y
    };
    y += release_dip(t);
    let mut out = [(0.0, 0.0); 4];
    for j in 0..4 {
        out[j] = (cx + d * (p - j as f64) * gap, y);
    }
    out
}

/// Live-mode hook positions for a batch where `next_j` (0..=4) candies have been released.
/// Smoothly holds the active hook directly above center (`cx`).
pub fn live_positions(batch: usize, batch_p: f64, entry_u: f64, exit_u: f64, dip: f64, width: f64, gap: f64, rail_y: f64) -> [(f64, f64); 4] {
    let d = if batch % 2 == 0 { 1.0 } else { -1.0 };
    let cx = (width as usize / 2) as f64;
    let off = (cx + 8.0) / gap;
    let top = batch == 2;

    let p = if top {
        batch_p
    } else if exit_u > 0.0 {
        smooth(exit_u, 0.0, 1.0, 3.0, 3.0 + off)
    } else if entry_u < 1.0 {
        smooth(entry_u, 0.0, 1.0, -off, 0.0)
    } else {
        batch_p
    };

    let mut y = if top {
        if exit_u > 0.0 {
            smooth(exit_u, 0.0, 1.0, rail_y, -14.0)
        } else {
            smooth(entry_u, 0.0, 1.0, -14.0, rail_y)
        }
    } else {
        rail_y
    };
    y += dip;

    let mut out = [(0.0, 0.0); 4];
    for j in 0..4 {
        out[j] = (cx + d * (p - j as f64) * gap, y);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rail_fixed_and_dip_positive() {
        for &r in &RELEASE {
            assert!(release_dip(r) > 0.5);
        }
        let pos = positions(2, 0.25, 89.0, 14.0, RAIL_Y);
        assert!(pos[0].1 < 0.0);
        let pos_arr = positions(2, 0.6, 89.0, 14.0, RAIL_Y);
        assert!((pos_arr[0].1 - RAIL_Y).abs() < 1e-6);
    }
}
