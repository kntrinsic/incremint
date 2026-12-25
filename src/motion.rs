use std::hash::{BuildHasher, RandomState};
use std::f64::consts::PI;

pub const RELEASE: [f64; 4] = [1.0, 116.0 / 90.0, 135.0 / 90.0, 152.0 / 90.0];
// Exact 30 Hz timings from scene3d/data/candy_00.json, bar_00.json, group.py, and early_exit.py
pub const FALL: f64 = 4.0 / 30.0;
pub const ENTRY_LR: f64 = 11.0 / 30.0;
pub const ENTRY_TOP: f64 = 9.0 / 30.0;
pub const EXIT_START: f64 = (164.0 / 3.0 + (99.0 - 164.0 / 3.0) / 3.0) / 30.0;
pub const EXIT_END: f64 = EXIT_START + 15.0 / 30.0;
// P01_04 frames 12–20: pull back 30 units at 50 units per hook spacing.
const PULLBACK_START: f64 = EXIT_START - 8.0 / 30.0;
const TURNAROUND: f64 = 3.0 - 30.0 / 50.0;
pub const PERIOD: f64 = 3.2;
pub const RAIL_Y: f64 = 6.0;
pub const HANG_OFFSET: f64 = 8.0;

// P03 (SplitCenter) exact 30 Hz phase boundaries from bar_00.json + group.py 1/3 intervals
pub const P03_ENTRY_OVER: f64 = 12.0 / 30.0;
pub const P03_ENTRY_END: f64 = 14.0 / 30.0;
pub const P03_HOLD_END: f64 = 26.0 / 30.0;
pub const P03_SQUEEZE_END: f64 = 34.0 / 30.0;
pub const P03_DROP0: f64 = 36.0 / 30.0;
pub const P03_RELEASE: [f64; 4] = [
    P03_DROP0,
    P03_DROP0 + 26.0 / 90.0,
    P03_DROP0 + 45.0 / 90.0,
    P03_DROP0 + 62.0 / 90.0,
];
pub const P03_EXIT_START: f64 = P03_RELEASE[3] + FALL + 8.0 / 30.0;
pub const P03_EXIT_DUR: f64 = 12.0 / 30.0;
pub const P03_SQ_RATIO: f64 = 16.0 / 50.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pattern {
    LeftToRight,
    RightToLeft,
    Top,
    SplitCenter,
}

pub const BATCHES: usize = 5;
pub type PatternPlan = [Pattern; BATCHES];

#[derive(Default)]
pub struct PatternPicker {
    next_from_right: bool,
}

impl PatternPicker {
    pub fn next_plan(&mut self) -> PatternPlan {
        // Draw once per batch. Two of the 20 slots are special, one per pattern.
        let random = RandomState::new();
        std::array::from_fn(|i| self.pick(random.hash_one(i) % 20))
    }

    fn pick(&mut self, roll: u64) -> Pattern {
        match roll {
            0 => Pattern::Top,
            1 => Pattern::SplitCenter,
            _ => {
                let from_right = self.next_from_right;
                self.next_from_right = !from_right;
                if from_right { Pattern::RightToLeft } else { Pattern::LeftToRight }
            }
        }
    }
}

impl Pattern {
    // Top enters vertically, then advances the hooks to the right.
    pub fn direction(self) -> f64 {
        if self == Self::RightToLeft { -1.0 } else { 1.0 }
    }
}

pub fn smooth(t: f64, a: f64, b: f64, v0: f64, v1: f64) -> f64 {
    let u = ((t - a) / (b - a)).clamp(0.0, 1.0);
    v0 + (v1 - v0) * u * u * (3.0 - 2.0 * u)
}

pub fn ease_out_quad(t: f64, a: f64, b: f64, v0: f64, v1: f64) -> f64 {
    let u = ((t - a) / (b - a)).clamp(0.0, 1.0);
    let inv = 1.0 - u;
    v0 + (v1 - v0) * (1.0 - inv * inv)
}

pub fn ease_in_quad(t: f64, a: f64, b: f64, v0: f64, v1: f64) -> f64 {
    let u = ((t - a) / (b - a)).clamp(0.0, 1.0);
    v0 + (v1 - v0) * (u * u)
}

pub fn release_times(pattern: Pattern) -> [f64; 4] {
    if pattern == Pattern::SplitCenter {
        P03_RELEASE
    } else {
        RELEASE
    }
}

/// Normalized X release offset (in `gap` units) from center for candy `j`.
pub fn release_dx(pattern: Pattern, j: usize) -> f64 {
    if pattern == Pattern::SplitCenter {
        const NORM: [f64; 4] = [1.5, 0.5, -0.5, -1.5];
        NORM[j.min(3)] * P03_SQ_RATIO
    } else {
        0.0
    }
}

fn horizontal_exit(t: f64, off: f64) -> f64 {
    if t <= EXIT_START {
        smooth(t, PULLBACK_START, EXIT_START, 3.0, TURNAROUND)
    } else {
        ease_in_quad(t, EXIT_START, EXIT_END, TURNAROUND, 3.0 + off)
    }
}

fn progress(t: f64, off: f64) -> f64 {
    if t <= ENTRY_LR {
        ease_out_quad(t, 0.0, ENTRY_LR, -off, 0.0)
    } else if t <= RELEASE[0] {
        0.0
    } else if t <= RELEASE[1] {
        smooth(t, RELEASE[0], RELEASE[1], 0.0, 1.0)
    } else if t <= RELEASE[2] {
        smooth(t, RELEASE[1], RELEASE[2], 1.0, 2.0)
    } else if t <= RELEASE[3] {
        smooth(t, RELEASE[2], RELEASE[3], 2.0, 3.0)
    } else if off == 0.0 {
        3.0
    } else {
        horizontal_exit(t, off)
    }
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

pub fn release_dip_for(pattern: Pattern, t: f64) -> f64 {
    if pattern != Pattern::SplitCenter {
        return release_dip(t);
    }
    let mut dy = 0.0;
    for &r in &P03_RELEASE {
        if (r - 0.06..r + 0.03).contains(&t) {
            dy += smooth(t, r - 0.06, r + 0.03, 0.0, 1.4);
        } else if (r + 0.03..r + 0.13).contains(&t) {
            dy += smooth(t, r + 0.03, r + 0.13, 1.4, 0.0);
        }
    }
    dy
}

/// Start free fall at the actual hook dip while keeping the rail fixed.
#[allow(dead_code)]
pub fn release_height(index: usize) -> f64 {
    RAIL_Y + release_dip(RELEASE[index.min(3)]) + HANG_OFFSET
}

pub fn release_height_for(pattern: Pattern, index: usize) -> f64 {
    let rels = release_times(pattern);
    RAIL_Y + release_dip_for(pattern, rels[index.min(3)]) + HANG_OFFSET
}

/// Horizontal pendulum lag and damped overshoot (matching crane_00.json).
pub fn candy_sway(pattern: Pattern, t: f64) -> f64 {
    match pattern {
        Pattern::Top | Pattern::SplitCenter => 0.0,
        Pattern::LeftToRight | Pattern::RightToLeft => {
            let d = pattern.direction();
            let lag_end = ENTRY_LR - 0.08;
            if t < lag_end {
                -d * 1.4
            } else if t < ENTRY_LR {
                smooth(t, lag_end, ENTRY_LR, -d * 1.4, 0.0)
            } else if t < ENTRY_LR + 0.40 {
                let u = t - ENTRY_LR;
                d * 1.5 * (-7.0 * u).exp() * (u * 24.0).sin()
            } else {
                0.0
            }
        }
    }
}

/// Gentle idle sway while waiting for the next progress step or click.
pub fn idle_sway(anim_time: f64) -> f64 {
    (anim_time * 2.0 * PI * 0.55).sin() * 0.55
}

pub fn positions(pattern: Pattern, t: f64, width: f64, gap: f64, rail_y: f64) -> [(f64, f64); 4] {
    let cx = (width as usize / 2) as f64;
    if pattern == Pattern::SplitCenter {
        let norm = [1.5 * gap, 0.5 * gap, -0.5 * gap, -1.5 * gap];
        let sq = norm.map(|v| v * P03_SQ_RATIO);
        let out_off = cx + 8.0;
        let entry = [out_off + gap, out_off, -out_off, -(out_off + gap)];
        let exit_pos = [
            out_off + gap + 4.0,
            out_off + 4.0,
            -(out_off + 4.0),
            -(out_off + gap + 4.0),
        ];
        let dip = release_dip_for(pattern, t);
        let mut out = [(0.0, 0.0); 4];
        for j in 0..4 {
            let dx = if t < P03_ENTRY_OVER {
                smooth(t, 0.0, P03_ENTRY_OVER, entry[j], 0.48 * norm[j])
            } else if t < P03_ENTRY_END {
                smooth(t, P03_ENTRY_OVER, P03_ENTRY_END, 0.48 * norm[j], norm[j])
            } else if t < P03_HOLD_END {
                norm[j]
            } else if t < P03_SQUEEZE_END {
                ease_out_quad(t, P03_HOLD_END, P03_SQUEEZE_END, norm[j], sq[j])
            } else if t < P03_EXIT_START {
                sq[j]
            } else {
                ease_in_quad(
                    t,
                    P03_EXIT_START,
                    P03_EXIT_START + P03_EXIT_DUR,
                    sq[j],
                    exit_pos[j],
                )
            };
            out[j] = (cx + dx, rail_y + dip);
        }
        return out;
    }

    let d = pattern.direction();
    let off = (cx + 8.0) / gap;
    let top = pattern == Pattern::Top;
    let p = progress(t, if top { 0.0 } else { off });
    let mut y = if top {
        let mut ty = ease_out_quad(t, 0.0, ENTRY_TOP, -14.0, rail_y);
        if t >= EXIT_START {
            ty = ease_in_quad(t, EXIT_START, EXIT_END, rail_y, -14.0);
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

/// Live-mode hook positions for a batch where `batch_p` tracks active index.
#[allow(clippy::too_many_arguments)]
pub fn live_positions(
    pattern: Pattern,
    batch_p: f64,
    entry_u: f64,
    exit_elapsed: f64,
    dip: f64,
    width: f64,
    gap: f64,
    rail_y: f64,
) -> [(f64, f64); 4] {
    let cx = (width as usize / 2) as f64;
    if pattern == Pattern::SplitCenter {
        let exit_u = exit_elapsed / P03_EXIT_DUR;
        let norm = [1.5 * gap, 0.5 * gap, -0.5 * gap, -1.5 * gap];
        let sq = norm.map(|v| v * P03_SQ_RATIO);
        let out_off = cx + 8.0;
        let entry = [out_off + gap, out_off, -out_off, -(out_off + gap)];
        let exit_pos = [
            out_off + gap + 4.0,
            out_off + 4.0,
            -(out_off + 4.0),
            -(out_off + gap + 4.0),
        ];
        let mut out = [(0.0, 0.0); 4];
        for j in 0..4 {
            let dx = if exit_u > 0.0 {
                ease_in_quad(exit_u, 0.0, 1.0, sq[j], exit_pos[j])
            } else if entry_u < 0.36 {
                smooth(entry_u, 0.0, 0.36, entry[j], 0.48 * norm[j])
            } else if entry_u < 0.44 {
                smooth(entry_u, 0.36, 0.44, 0.48 * norm[j], norm[j])
            } else if entry_u < 0.72 {
                norm[j]
            } else if entry_u < 1.0 {
                ease_out_quad(entry_u, 0.72, 1.0, norm[j], sq[j])
            } else {
                sq[j]
            };
            out[j] = (cx + dx, rail_y + dip);
        }
        return out;
    }

    let d = pattern.direction();
    let off = (cx + 8.0) / gap;
    let top = pattern == Pattern::Top;

    let p = if top {
        batch_p
    } else if exit_elapsed > 0.0 {
        horizontal_exit(RELEASE[3] + exit_elapsed, off)
    } else if entry_u < 1.0 {
        ease_out_quad(entry_u, 0.0, 1.0, -off, 0.0)
    } else {
        batch_p
    };

    let mut y = if top {
        if exit_elapsed > 0.0 {
            ease_in_quad(exit_elapsed, 0.0, EXIT_END - EXIT_START, rail_y, -14.0)
        } else {
            ease_out_quad(entry_u, 0.0, 1.0, -14.0, rail_y)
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
    fn special_patterns_each_get_one_slot_and_preserve_alternation() {
        use Pattern::*;
        let mut picker = PatternPicker::default();
        let slots = (0..20).map(|roll| picker.pick(roll)).collect::<Vec<_>>();
        assert_eq!(slots.iter().filter(|&&p| p == Top).count(), 1);
        assert_eq!(slots.iter().filter(|&&p| p == SplitCenter).count(), 1);
        assert_eq!(slots.iter().filter(|&&p| p == LeftToRight).count(), 9);
        assert_eq!(slots.iter().filter(|&&p| p == RightToLeft).count(), 9);

        let first = [2, 0, 3, 4, 1].map(|roll| picker.pick(roll));
        let next = [1, 0, 0, 19, 2].map(|roll| picker.pick(roll));
        assert_eq!(first, [LeftToRight, Top, RightToLeft, LeftToRight, SplitCenter]);
        assert_eq!(next, [SplitCenter, Top, Top, RightToLeft, LeftToRight]);
    }

    #[test]
    fn rail_fixed_and_dip_positive() {
        for &r in &RELEASE {
            assert!(release_dip(r) > 0.5);
        }
        for &r in &P03_RELEASE {
            assert!(release_dip_for(Pattern::SplitCenter, r) > 0.5);
        }
        let pos = positions(Pattern::Top, 0.08, 89.0, 14.0, RAIL_Y);
        assert!(pos[0].1 < 0.0);
        let pos_arr = positions(Pattern::Top, 0.4, 89.0, 14.0, RAIL_Y);
        assert!((pos_arr[0].1 - RAIL_Y).abs() < 1e-6);
    }

    #[test]
    fn horizontal_pullback_matches_demo_and_live() {
        for (pattern, direction) in [(Pattern::LeftToRight, 1.0), (Pattern::RightToLeft, -1.0)] {
            for gap in [3.0, 13.0] {
                for (t, offset) in [
                    (RELEASE[3] + FALL, 0.0),
                    (EXIT_START - 4.0 / 30.0, -0.3 * gap),
                    (EXIT_START, -0.6 * gap),
                    (EXIT_END, 52.0),
                ] {
                    let demo = positions(pattern, t, 89.0, gap, RAIL_Y);
                    let live = live_positions(
                        pattern, 3.0, 1.0, t - RELEASE[3], 0.0, 89.0, gap, RAIL_Y,
                    );
                    for j in 0..4 {
                        let x = 44.0 + direction * ((3 - j) as f64 * gap + offset);
                        assert!((demo[j].0 - x).abs() < 1e-6);
                        assert!((live[j].0 - x).abs() < 1e-6);
                    }
                }
            }
        }
        assert_eq!(positions(Pattern::Top, EXIT_START, 89.0, 13.0, RAIL_Y)[3].0, 44.0);
    }

    #[test]
    fn split_center_phases_and_release_dx() {
        let gap = 14.0;
        let cx = 44.0;
        let p_enter = positions(Pattern::SplitCenter, 0.0, 89.0, gap, RAIL_Y);
        assert!(p_enter[0].0 > cx && p_enter[1].0 > cx);
        assert!(p_enter[2].0 < cx && p_enter[3].0 < cx);

        let p_hold = positions(Pattern::SplitCenter, 0.65, 89.0, gap, RAIL_Y);
        assert!((p_hold[0].0 - (cx + 1.5 * gap)).abs() < 1e-6);
        assert!((p_hold[3].0 - (cx - 1.5 * gap)).abs() < 1e-6);

        let p_sq = positions(Pattern::SplitCenter, P03_DROP0, 89.0, gap, RAIL_Y);
        assert!((p_sq[0].0 - (cx + release_dx(Pattern::SplitCenter, 0) * gap)).abs() < 1e-6);
        assert!((p_sq[3].0 - (cx + release_dx(Pattern::SplitCenter, 3) * gap)).abs() < 1e-6);

        assert!(release_dx(Pattern::SplitCenter, 0) > release_dx(Pattern::SplitCenter, 1));
        assert!(release_dx(Pattern::SplitCenter, 1) > release_dx(Pattern::SplitCenter, 2));
        assert!(release_dx(Pattern::SplitCenter, 2) > release_dx(Pattern::SplitCenter, 3));
        assert_eq!(release_dx(Pattern::LeftToRight, 0), 0.0);
    }
}
