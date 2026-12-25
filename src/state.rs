use crate::motion::{
    BATCHES, EXIT_END, EXIT_START, FALL, HANG_OFFSET, P03_EXIT_DUR, Pattern, RAIL_Y, RELEASE,
    PatternPicker, PatternPlan, idle_sway, live_positions, positions, release_dip, release_dx,
};
use crate::sfx::SfxEvent;
use std::collections::VecDeque;

pub const TOTAL_STEPS: usize = BATCHES * 4;
pub const RISE_TIME: f64 = 0.20;
pub const WRAP_DURATION: f64 = 4.5;
pub const OPEN_DURATION: f64 = 0.90;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[allow(dead_code)]
pub enum JobPhase {
    Connecting,
    Downloading,
    Verifying,
    Wrapping,
    WaitingClick,
    Opening,
    Finished,
    Failed,
    Cancelled,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub enum ProgressInput {
    Exact { done: u64, total: u64 },
    Percent(f64),
    Indeterminate { done: Option<u64> },
    Phase(JobPhase),
    Message(String),
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct FallingCandy {
    pub batch: usize,
    pub j: usize,
    pub start_dx: f64,
    pub start_y: f64,
    pub elapsed: f64,
    pub landed: bool,
    pub rise_elapsed: f64,
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Scene {
    pub show_rail: bool,
    pub pattern: Pattern,
    pub batch: usize,
    pub motion: HookMotion,
    pub hanging: [bool; 4],
    pub sway_x: f64,
    pub falling: Vec<FallingCandy>,
    pub fill_level: f64,
    pub wrap_elapsed: Option<f64>,
    pub waiting_click: bool,
    pub open_progress: f64,
    pub anim_time: f64,
    pub spinner_phase: f64,
    pub pulse_hint: bool,
    pub failed: bool,
}

// Keep motion independent of terminal size until the renderer chooses a layout.
#[derive(Debug, Clone, Copy)]
pub enum HookMotion {
    Demo { t: f64 },
    Live { progress: f64, entry: f64, exit: f64, dip: f64 },
}

impl Scene {
    pub fn hooks(&self, width: usize, gap: f64) -> [(f64, f64); 4] {
        match self.motion {
            HookMotion::Demo { t } => positions(self.pattern, t, width as f64, gap, RAIL_Y),
            HookMotion::Live { progress, entry, exit, dip } => {
                live_positions(self.pattern, progress, entry, exit, dip, width as f64, gap, RAIL_Y)
            }
        }
    }
}

pub struct LiveState {
    pub phase: JobPhase,
    pub anim_time: f64,
    pub done_bytes: Option<u64>,
    pub total_bytes: Option<u64>,
    pub approx_pct: Option<f64>,
    pub is_approx: bool,
    pub status_message: String,

    target_steps: usize,
    released: usize,
    landed: usize,
    last_progress_time: f64,
    pub stalled: bool,

    // Batch choreography
    patterns: PatternPlan,
    batch: usize,
    batch_consumed: usize,
    batch_entry_u: f64,
    exit_elapsed: f64,
    batch_p: f64,
    dip_timer: Option<f64>,
    release_cooldown: f64,
    slide_sfx_played: bool,
    exit_sfx_played: bool,
    chain_sfx_played: [bool; 4],

    falling: Vec<FallingCandy>,
    wrap_elapsed: f64,
    waiting_elapsed: f64,
    open_elapsed: f64,

    // Config mirrors
    pub click_to_open: bool,
    pub auto_open_seconds: f64,
    pub no_final_animation: bool,
    pub fast_finish_max_secs: f64,

    pending_sfx: VecDeque<SfxEvent>,
    job_succeeded: bool,
}

impl LiveState {
    pub fn new(
        click_to_open: bool,
        auto_open_seconds: f64,
        no_final_animation: bool,
        fast_finish_max_secs: f64,
    ) -> Self {
        Self {
            phase: JobPhase::Connecting,
            anim_time: 0.0,
            done_bytes: None,
            total_bytes: None,
            approx_pct: None,
            is_approx: false,
            status_message: String::new(),
            target_steps: 0,
            released: 0,
            landed: 0,
            last_progress_time: 0.0,
            stalled: false,
            patterns: PatternPicker::default().next_plan(),
            batch: 0,
            batch_consumed: 0,
            batch_entry_u: 0.0,
            exit_elapsed: 0.0,
            batch_p: 0.0,
            dip_timer: None,
            release_cooldown: 0.0,
            slide_sfx_played: false,
            exit_sfx_played: false,
            chain_sfx_played: [false; 4],
            falling: Vec::new(),
            wrap_elapsed: 0.0,
            waiting_elapsed: 0.0,
            open_elapsed: 0.0,
            click_to_open,
            auto_open_seconds,
            no_final_animation,
            fast_finish_max_secs,
            pending_sfx: VecDeque::new(),
            job_succeeded: false,
        }
    }

    pub fn drain_sfx(&mut self) -> Vec<SfxEvent> {
        self.pending_sfx.drain(..).collect()
    }

    pub fn apply_input(&mut self, input: ProgressInput) {
        if matches!(
            self.phase,
            JobPhase::Failed | JobPhase::Cancelled | JobPhase::Finished | JobPhase::Opening
        ) {
            return;
        }
        match input {
            ProgressInput::Exact { done, total } => {
                self.done_bytes = Some(done);
                self.total_bytes = Some(total);
                self.is_approx = false;
                if total > 0 {
                    let frac = (done as f64 / total as f64).clamp(0.0, 1.0);
                    self.approx_pct = Some(frac * 100.0);
                    let t = ((20 * done as u128) / total as u128).min(TOTAL_STEPS as u128) as usize;
                    if t > self.target_steps {
                        self.target_steps = t;
                        self.last_progress_time = self.anim_time;
                        self.stalled = false;
                    }
                }
                if matches!(self.phase, JobPhase::Connecting) {
                    self.phase = JobPhase::Downloading;
                }
            }
            ProgressInput::Percent(pct) => {
                let clamped = pct.clamp(0.0, 100.0);
                self.is_approx = true;
                self.approx_pct = Some(clamped);
                // Rounded display percentages cap at 19 until success is confirmed.
                let t = ((clamped / 5.0).floor() as usize).min(TOTAL_STEPS - 1);
                if t > self.target_steps {
                    self.target_steps = t;
                    self.last_progress_time = self.anim_time;
                    self.stalled = false;
                }
                if matches!(self.phase, JobPhase::Connecting) {
                    self.phase = JobPhase::Downloading;
                }
            }
            ProgressInput::Indeterminate { done } => {
                if let Some(d) = done {
                    if self.done_bytes.map_or(true, |prev| d > prev) {
                        self.done_bytes = Some(d);
                        self.last_progress_time = self.anim_time;
                        self.stalled = false;
                    }
                }
                if matches!(self.phase, JobPhase::Connecting) {
                    self.phase = JobPhase::Downloading;
                }
            }
            ProgressInput::Message(msg) => {
                self.status_message = msg;
            }
            ProgressInput::Phase(p) => match p {
                JobPhase::Finished => self.mark_succeeded(),
                JobPhase::Failed => self.mark_failed(),
                JobPhase::Cancelled => self.mark_cancelled(),
                other => {
                    if !self.job_succeeded {
                        self.phase = other;
                    }
                }
            },
        }
    }

    pub fn mark_succeeded(&mut self) {
        if self.job_succeeded
            || matches!(self.phase, JobPhase::Failed | JobPhase::Cancelled)
        {
            return;
        }
        self.job_succeeded = true;
        self.approx_pct = Some(100.0);
        self.target_steps = TOTAL_STEPS;
        self.stalled = false;
        if self.no_final_animation {
            self.released = TOTAL_STEPS;
            self.landed = TOTAL_STEPS;
            self.phase = JobPhase::Finished;
        }
    }

    pub fn mark_failed(&mut self) {
        if matches!(self.phase, JobPhase::Cancelled) {
            return;
        }
        self.phase = JobPhase::Failed;
    }

    pub fn mark_cancelled(&mut self) {
        if matches!(self.phase, JobPhase::WaitingClick | JobPhase::Opening) {
            // Cancelling during post-success animation skips remaining animation.
            self.phase = JobPhase::Finished;
        } else {
            self.phase = JobPhase::Cancelled;
        }
    }

    pub fn trigger_open(&mut self) {
        if self.phase == JobPhase::WaitingClick {
            self.phase = JobPhase::Opening;
            self.open_elapsed = 0.0;
            self.pending_sfx.push_back(SfxEvent::Complete);
        }
    }

    pub fn is_done(&self) -> bool {
        matches!(
            self.phase,
            JobPhase::Finished | JobPhase::Failed | JobPhase::Cancelled
        )
    }

    pub fn tick(&mut self, dt: f64) {
        let dt = dt.clamp(0.0, 0.1);
        self.anim_time += dt;

        if matches!(
            self.phase,
            JobPhase::Failed | JobPhase::Cancelled | JobPhase::Finished
        ) {
            return;
        }

        if self.phase == JobPhase::Opening {
            self.open_elapsed += dt;
            if self.open_elapsed >= OPEN_DURATION {
                self.phase = JobPhase::Finished;
            }
            return;
        }

        if self.phase == JobPhase::WaitingClick {
            self.waiting_elapsed += dt;
            if self.auto_open_seconds > 0.0 && self.waiting_elapsed >= self.auto_open_seconds {
                self.trigger_open();
            }
            return;
        }

        if self.phase == JobPhase::Wrapping {
            let speed = if self.fast_finish_max_secs > 0.0 && self.fast_finish_max_secs < 2.0 {
                2.2
            } else {
                1.0
            };
            self.wrap_elapsed += dt * speed;
            let wrap_end = if self.click_to_open {
                1.35 // Present wrapped + confetti burst, then pause for click
            } else {
                WRAP_DURATION
            };
            if self.wrap_elapsed >= wrap_end {
                if self.click_to_open {
                    self.phase = JobPhase::WaitingClick;
                    self.waiting_elapsed = 0.0;
                } else {
                    self.pending_sfx.push_back(SfxEvent::Complete);
                    self.phase = JobPhase::Finished;
                }
            }
            return;
        }

        // Stall indicator (only while actively downloading and not yet succeeded)
        if !self.job_succeeded
            && self.phase == JobPhase::Downloading
            && self.anim_time - self.last_progress_time > 3.0
        {
            self.stalled = true;
        }

        // Catch-up speed when behind or after job succeeded
        let behind = self.target_steps.saturating_sub(self.released);
        let speed = if self.job_succeeded || behind >= 4 {
            3.2
        } else {
            1.0
        };
        let eff_dt = dt * speed;

        // Advance active falling candies & liquid rises
        let mut landed_now = 0;
        for f in &mut self.falling {
            if !f.landed {
                f.elapsed += eff_dt;
                if f.elapsed >= FALL {
                    f.landed = true;
                    f.rise_elapsed = 0.0;
                    landed_now += 1;
                }
            } else if f.rise_elapsed < RISE_TIME {
                f.rise_elapsed = (f.rise_elapsed + eff_dt).min(RISE_TIME);
            }
        }
        self.landed += landed_now;

        if let Some(d) = &mut self.dip_timer {
            *d += eff_dt;
            if *d > 0.25 {
                self.dip_timer = None;
            }
        }
        if self.release_cooldown > 0.0 {
            self.release_cooldown = (self.release_cooldown - eff_dt).max(0.0);
        }

        // Advance batch entry / exit / release queue
        let pattern = self.patterns[self.batch];
        let is_split = pattern == Pattern::SplitCenter;
        let (slide_start, exit_end) = match pattern {
            Pattern::LeftToRight | Pattern::RightToLeft => {
                (EXIT_START - RELEASE[3], EXIT_END - RELEASE[3])
            }
            Pattern::Top => (0.0, EXIT_END - EXIT_START),
            Pattern::SplitCenter => (0.0, P03_EXIT_DUR),
        };
        if self.batch_consumed == 4 {
            self.exit_elapsed = (self.exit_elapsed + eff_dt).min(exit_end);
            if !self.exit_sfx_played && self.exit_elapsed >= slide_start {
                if is_split {
                    self.pending_sfx.push_back(SfxEvent::SlideOutRight);
                    self.pending_sfx.push_back(SfxEvent::SlideOutLeft);
                } else {
                    let ev = if pattern != Pattern::RightToLeft {
                        SfxEvent::SlideOutRight
                    } else {
                        SfxEvent::SlideOutLeft
                    };
                    self.pending_sfx.push_back(ev);
                }
                self.exit_sfx_played = true;
            }
            if self.exit_elapsed >= exit_end && self.released < TOTAL_STEPS {
                self.exit_elapsed = 0.0;
                self.batch_entry_u = 0.0;
                self.batch_consumed = 0;
                self.batch_p = 0.0;
                self.batch += 1;
                self.slide_sfx_played = false;
                self.exit_sfx_played = false;
                self.chain_sfx_played = [false; 4];
            }
        } else if self.batch_entry_u < 1.0 {
            if !self.slide_sfx_played {
                if is_split {
                    self.pending_sfx.push_back(SfxEvent::SlideInRight);
                    self.pending_sfx.push_back(SfxEvent::SlideInLeft);
                } else {
                    let ev = if pattern != Pattern::RightToLeft {
                        SfxEvent::SlideInRight
                    } else {
                        SfxEvent::SlideInLeft
                    };
                    self.pending_sfx.push_back(ev);
                }
                self.slide_sfx_played = true;
            }
            let entry_dur = if is_split { 1.13 } else { 0.37 };
            self.batch_entry_u = (self.batch_entry_u + eff_dt / entry_dur).min(1.0);
        } else {
            // Smoothly slide active hook toward current consumed index (SplitCenter stays fixed)
            if !is_split {
                let goal_p = (self.batch_consumed as f64).min(3.0);
                let diff = goal_p - self.batch_p;
                if diff.abs() > 0.01 {
                    if self.batch_consumed > 0
                        && self.batch_consumed < 4
                        && !self.chain_sfx_played[self.batch_consumed]
                    {
                        let ev = if pattern != Pattern::RightToLeft {
                            SfxEvent::ChainRight
                        } else {
                            SfxEvent::ChainLeft
                        };
                        self.pending_sfx.push_back(ev);
                        self.chain_sfx_played[self.batch_consumed] = true;
                    }
                    let step = eff_dt * 5.0;
                    if diff.abs() <= step {
                        self.batch_p = goal_p;
                    } else {
                        self.batch_p += diff.signum() * step;
                    }
                } else {
                    self.batch_p = goal_p;
                }
            }

            let aligned = is_split || (self.batch_p - self.batch_consumed as f64).abs() < 0.08;
            if self.released < self.target_steps
                && self.batch_consumed < 4
                && self.release_cooldown <= 0.0
                && aligned
            {
                let j = self.batch_consumed;
                let idx = self.released;
                self.released += 1;
                self.batch_consumed += 1;
                self.dip_timer = Some(0.0);
                self.release_cooldown = if self.job_succeeded { 0.06 } else { 0.14 };
                self.falling.push(FallingCandy {
                    batch: self.batch,
                    j,
                    start_dx: release_dx(pattern, j),
                    start_y: RAIL_Y + HANG_OFFSET + 1.0,
                    elapsed: 0.0,
                    landed: false,
                    rise_elapsed: 0.0,
                });
                let _ = idx;
                self.pending_sfx.push_back(SfxEvent::Drop);
            }
        }

        // Keep the final hooks visible until they have slid off screen.
        if self.job_succeeded
            && self.landed >= TOTAL_STEPS
            && self.exit_elapsed >= exit_end
            && self.falling.iter().all(|f| f.landed && f.rise_elapsed >= RISE_TIME)
        {
            self.phase = JobPhase::Wrapping;
            self.wrap_elapsed = 0.0;
            self.pending_sfx.push_back(SfxEvent::Wrap);
        }
    }

    pub fn fill_level(&self) -> f64 {
        let mut level = 0.0;
        for f in &self.falling {
            if f.landed {
                let u = (f.rise_elapsed / RISE_TIME).clamp(0.0, 1.0);
                level += u * u * (3.0 - 2.0 * u);
            }
        }
        level.min(TOTAL_STEPS as f64)
    }

    pub fn to_scene(&self) -> Scene {
        let dip = match self.dip_timer {
            Some(dt) => {
                // Quick dip matching release_dip peak around RELEASE[1]
                let r = RELEASE[1];
                release_dip((r - 0.07) + dt)
            }
            None => 0.0,
        };
        let pattern = self.patterns[self.batch];
        let mut hanging = [false; 4];
        for j in 0..4 {
            hanging[j] = j >= self.batch_consumed && (self.released + (j - self.batch_consumed)) < TOTAL_STEPS;
        }
        let show_rail = !matches!(
            self.phase,
            JobPhase::Wrapping | JobPhase::WaitingClick | JobPhase::Opening | JobPhase::Finished
        );
        let sway_x = if matches!(pattern, Pattern::Top | Pattern::SplitCenter) {
            0.0
        } else if self.batch_entry_u < 1.0 {
            let d = pattern.direction();
            -d * 1.2 * (1.0 - self.batch_entry_u)
        } else {
            idle_sway(self.anim_time)
        };
        let wrap_elapsed = if matches!(
            self.phase,
            JobPhase::Wrapping | JobPhase::WaitingClick | JobPhase::Opening | JobPhase::Finished
        ) {
            Some(self.wrap_elapsed)
        } else {
            None
        };
        let open_progress = if self.phase == JobPhase::Opening {
            (self.open_elapsed / OPEN_DURATION).clamp(0.0, 1.0)
        } else if self.phase == JobPhase::Finished && self.click_to_open && !self.no_final_animation {
            1.0
        } else {
            0.0
        };
        Scene {
            show_rail,
            pattern,
            batch: self.batch,
            motion: HookMotion::Live {
                progress: self.batch_p,
                entry: self.batch_entry_u,
                exit: self.exit_elapsed,
                dip,
            },
            hanging,
            sway_x,
            falling: self.falling.clone(),
            fill_level: self.fill_level(),
            wrap_elapsed,
            waiting_click: self.phase == JobPhase::WaitingClick,
            open_progress,
            anim_time: self.anim_time,
            spinner_phase: self.anim_time * 6.0,
            pulse_hint: self.phase == JobPhase::WaitingClick
                && ((self.waiting_elapsed * 2.5).sin() > -0.2),
            failed: matches!(self.phase, JobPhase::Failed | JobPhase::Cancelled),
        }
    }

    pub fn summary_line(&self, max_cols: usize) -> String {
        let phase_label = match self.phase {
            JobPhase::Connecting => "Connecting",
            JobPhase::Downloading if self.stalled => "Waiting",
            JobPhase::Downloading => "Downloading",
            JobPhase::Verifying => "Verifying",
            JobPhase::Wrapping => "Wrapping",
            JobPhase::WaitingClick => "Click gift / Enter to open",
            JobPhase::Opening => "Opening",
            JobPhase::Finished => "Done",
            JobPhase::Failed => "Failed",
            JobPhase::Cancelled => "Cancelled",
        };
        let pct_str = match (self.approx_pct, self.is_approx) {
            (Some(p), true) => format!("~{:5.1}%", p),
            (Some(p), false) => format!("{:5.1}%", p),
            (None, _) => {
                let frames = ['|', '/', '-', '\\'];
                let ch = frames[(self.anim_time * 6.0) as usize % frames.len()];
                format!("  [{}] ", ch)
            }
        };
        let bytes_str = match (self.done_bytes, self.total_bytes) {
            (Some(d), Some(t)) if t > 0 => format!(" {} / {}", fmt_bytes(d), fmt_bytes(t)),
            (Some(d), _) => format!(" {}", fmt_bytes(d)),
            _ => String::new(),
        };
        let s = format!(
            "[{} {}/20] {}{}  (Tab: view)",
            pct_str, self.landed, phase_label, bytes_str
        );
        if s.chars().count() > max_cols {
            s.chars().take(max_cols).collect()
        } else {
            s
        }
    }
}

pub fn fmt_bytes(b: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KiB", "MiB", "GiB", "TiB"];
    let mut v = b as f64;
    let mut u = 0;
    while v >= 1024.0 && u + 1 < UNITS.len() {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 {
        format!("{b} B")
    } else {
        format!("{v:.1} {}", UNITS[u])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn live_patterns_control_hooks_drops_and_sound_independent_of_batch_index() {
        use Pattern::*;
        let mut st = LiveState::new(false, 0.0, false, 1.8);
        st.patterns = [LeftToRight, Top, RightToLeft, SplitCenter, SplitCenter];
        st.mark_succeeded();
        let mut entries = Vec::new();
        for _ in 0..300 {
            st.tick(1.0 / 30.0);
            let scene = st.to_scene();
            assert_eq!(scene.pattern, st.patterns[scene.batch]);
            for ev in st.drain_sfx() {
                if matches!(ev, SfxEvent::SlideInRight | SfxEvent::SlideInLeft) {
                    entries.push(ev);
                    if scene.batch == 2 {
                        assert!(scene.hooks(89, 13.0)[0].0 > 44.0);
                    }
                }
            }
            if st.is_done() {
                break;
            }
        }
        use SfxEvent::{SlideInLeft, SlideInRight};
        assert_eq!(entries, [
            SlideInRight, SlideInRight, SlideInLeft,
            SlideInRight, SlideInLeft, SlideInRight, SlideInLeft,
        ]);
        assert_eq!(st.landed, TOTAL_STEPS);
        assert!(st.is_done());
        for f in &st.falling {
            assert_eq!(f.start_dx != 0.0, f.batch >= 3);
        }
    }

    #[test]
    fn exact_progress_drops_and_wraps_on_success() {
        let mut st = LiveState::new(false, 0.0, false, 1.8);
        st.apply_input(ProgressInput::Exact {
            done: 50,
            total: 100,
        });
        assert_eq!(st.target_steps, 10);
        for _ in 0..200 {
            st.tick(1.0 / 30.0);
        }
        assert_eq!(st.landed, 10);
        assert_eq!(st.phase, JobPhase::Downloading);
        st.mark_succeeded();
        for _ in 0..300 {
            st.tick(1.0 / 30.0);
        }
        assert_eq!(st.landed, 20);
        assert_eq!(st.phase, JobPhase::Finished);
    }

    #[test]
    fn final_batch_pulls_back_before_slide_and_wrap() {
        let mut st = LiveState::new(false, 0.0, false, 1.8);
        st.patterns[BATCHES - 1] = Pattern::LeftToRight;
        st.mark_succeeded();
        let mut saw_pullback = false;
        let mut saw_slide = false;
        for _ in 0..300 {
            st.tick(1.0 / 30.0);
            if st.released < TOTAL_STEPS {
                continue;
            }
            let x = st.to_scene().hooks(89, 13.0)[3].0;
            if st.phase == JobPhase::Wrapping {
                assert!(saw_pullback && saw_slide);
                assert!(x > 89.0);
                return;
            }
            if x < 43.0 && !st.exit_sfx_played {
                assert_eq!(st.landed, TOTAL_STEPS);
                saw_pullback = true;
            }
            if x > 44.0 {
                assert!(st.exit_sfx_played);
                saw_slide = true;
            }
        }
        panic!("final batch never reached wrapping");
    }

    #[test]
    fn rounded_pct_caps_at_19_until_success() {
        let mut st = LiveState::new(true, 0.0, false, 1.8);
        st.apply_input(ProgressInput::Percent(100.0));
        assert_eq!(st.target_steps, 19);
        for _ in 0..400 {
            st.tick(1.0 / 30.0);
        }
        assert_eq!(st.landed, 19);
        assert_ne!(st.phase, JobPhase::Wrapping);
    }

    #[test]
    fn failure_never_wraps() {
        let mut st = LiveState::new(true, 0.0, false, 1.8);
        st.apply_input(ProgressInput::Exact {
            done: 100,
            total: 100,
        });
        st.mark_failed();
        for _ in 0..100 {
            st.tick(1.0 / 30.0);
        }
        assert_eq!(st.phase, JobPhase::Failed);
    }
}
