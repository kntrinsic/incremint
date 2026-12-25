use crate::motion::{
    BATCHES, EXIT_START, FALL, P03_EXIT_START, PERIOD, Pattern, PatternPicker, PatternPlan,
    RAIL_Y, candy_sway, positions, release_dx, release_height_for, release_times, smooth,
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
}

#[derive(Debug, Clone)]
#[allow(dead_code)]
pub struct Scene {
    pub show_rail: bool,
    pub pattern: Pattern,
    pub batch: usize,
    pub batch_time: f64,
    pub hanging: [bool; 4],
    pub sway_x: f64,
    pub falling: Option<FallingCandy>,
    pub fill_level: f64,
    pub wrap_elapsed: Option<f64>,
    pub waiting_click: bool,
    pub open_progress: f64,
    pub anim_time: f64,
    pub spinner_phase: f64,
    pub pulse_hint: bool,
    pub failed: bool,
}

impl Scene {
    pub fn hooks(&self, width: usize, gap: f64) -> [(f64, f64); 4] {
        positions(self.pattern, self.batch_time, width as f64, gap, RAIL_Y)
    }

    // The four falls do not overlap. Derive the visible candy from the same
    // clock as the hooks, without retaining a history of completed batches.
    pub fn falling_at(pattern: Pattern, batch: usize, t: f64) -> Option<FallingCandy> {
        release_times(pattern).into_iter().enumerate().find_map(|(j, release)| {
            let elapsed = t - release;
            (0.0..FALL).contains(&elapsed).then(|| FallingCandy {
                batch, j, elapsed,
                start_dx: release_dx(pattern, j),
                start_y: release_height_for(pattern, j),
            })
        })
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

    // The liquid meter is independent of the number of animated candies.
    target_steps: usize,
    filled_steps: usize,
    rise_from: f64,
    rise_elapsed: f64,
    highest_bytes: u64,
    highest_pct: f64,
    progress_pending: bool,
    last_progress_time: f64,
    pub stalled: bool,

    picker: PatternPicker,
    patterns: PatternPlan,
    batches_started: usize,
    batch_time: Option<f64>,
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
        let mut picker = PatternPicker::default();
        Self {
            phase: JobPhase::Connecting,
            anim_time: 0.0,
            done_bytes: None,
            total_bytes: None,
            approx_pct: None,
            is_approx: false,
            status_message: String::new(),
            target_steps: 0,
            filled_steps: 0,
            rise_from: 0.0,
            rise_elapsed: RISE_TIME,
            highest_bytes: 0,
            highest_pct: 0.0,
            progress_pending: false,
            last_progress_time: 0.0,
            stalled: false,
            patterns: picker.next_plan(),
            picker,
            batches_started: 0,
            batch_time: None,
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

    fn observe_progress(&mut self, bytes: u64, pct: f64, steps: usize) {
        if bytes > self.highest_bytes || pct > self.highest_pct || steps > self.target_steps {
            self.highest_bytes = self.highest_bytes.max(bytes);
            self.highest_pct = self.highest_pct.max(pct);
            self.target_steps = self.target_steps.max(steps);
            self.progress_pending = true;
            self.last_progress_time = self.anim_time;
            self.stalled = false;
        }
        if self.phase == JobPhase::Connecting {
            self.phase = JobPhase::Downloading;
        }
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
                    let pct = (done as f64 / total as f64).min(1.0) * 100.0;
                    self.approx_pct = Some(pct);
                    let steps = (TOTAL_STEPS as u128 * done.min(total) as u128) / total as u128;
                    self.observe_progress(done, pct, steps as usize);
                } else {
                    self.observe_progress(done, 0.0, 0);
                }
            }
            ProgressInput::Percent(pct) => {
                if !pct.is_finite() {
                    return;
                }
                let pct = pct.clamp(0.0, 100.0);
                self.is_approx = true;
                self.approx_pct = Some(pct);
                // Rounded percentages reserve the last step for confirmed success.
                let steps = ((pct / 5.0) as usize).min(TOTAL_STEPS - 1);
                self.observe_progress(0, pct, steps);
            }
            ProgressInput::Indeterminate { done } => {
                if let Some(d) = done {
                    self.done_bytes = Some(self.done_bytes.unwrap_or(0).max(d));
                }
                self.observe_progress(done.unwrap_or(0), 0.0, 0);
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
            self.filled_steps = TOTAL_STEPS;
            self.rise_elapsed = RISE_TIME;
            self.batch_time = None;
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

        // Only a new transfer observation can start another batch. Once
        // started, all four drops and the exit run on the demo timeline.
        if self.batch_time.is_none() {
            if self.job_succeeded && self.filled_steps == TOTAL_STEPS {
                self.begin_wrap();
                return;
            }
            if !self.progress_pending && !self.job_succeeded {
                return;
            }
            self.progress_pending = false;
            if self.batches_started > 0 && self.batches_started % BATCHES == 0 {
                self.patterns = self.picker.next_plan();
            }
            self.batches_started += 1;
            self.batch_time = Some(0.0);
            self.slide_sound(true);
        }

        let prev = self.batch_time.unwrap();
        let elapsed = if self.job_succeeded { dt * 3.2 } else { dt };
        let t = (prev + elapsed).min(PERIOD);
        let crossed = |at: f64| prev < at && at <= t;
        let pattern = self.patterns[self.batch()];
        self.rise_elapsed += elapsed;
        for (j, release) in release_times(pattern).into_iter().enumerate() {
            if crossed(release) {
                self.pending_sfx.push_back(SfxEvent::Drop);
            }
            if j < 3 && pattern != Pattern::SplitCenter && crossed(release + 0.04) {
                self.pending_sfx.push_back(if pattern == Pattern::RightToLeft {
                    SfxEvent::ChainLeft
                } else {
                    SfxEvent::ChainRight
                });
            }
            let landing = release + FALL;
            if crossed(landing) {
                // This landing accounts for all progress observed up to now.
                // Later updates during the exit can request the next batch.
                self.progress_pending = false;
                if self.target_steps > self.filled_steps {
                    self.rise_from = self.fill_level();
                    self.filled_steps = self.target_steps;
                    self.rise_elapsed = t - landing;
                }
            }
        }
        let exit = if pattern == Pattern::SplitCenter { P03_EXIT_START } else { EXIT_START };
        if crossed(exit) {
            self.slide_sound(false);
        }
        self.batch_time = (t < PERIOD).then_some(t);
        if self.batch_time.is_none() && self.job_succeeded && self.filled_steps == TOTAL_STEPS {
            self.begin_wrap();
        }
    }

    fn begin_wrap(&mut self) {
        self.phase = JobPhase::Wrapping;
        self.wrap_elapsed = 0.0;
        self.pending_sfx.push_back(SfxEvent::Wrap);
    }

    fn batch(&self) -> usize {
        self.batches_started.saturating_sub(1) % BATCHES
    }

    pub fn cycle(&self) -> usize {
        self.batches_started.saturating_sub(1) / BATCHES
    }

    fn slide_sound(&mut self, entering: bool) {
        let pattern = self.patterns[self.batch()];
        let (right, left) = if entering {
            (SfxEvent::SlideInRight, SfxEvent::SlideInLeft)
        } else {
            (SfxEvent::SlideOutRight, SfxEvent::SlideOutLeft)
        };
        if pattern != Pattern::RightToLeft {
            self.pending_sfx.push_back(right);
        }
        if matches!(pattern, Pattern::RightToLeft | Pattern::SplitCenter) {
            self.pending_sfx.push_back(left);
        }
    }

    pub fn fill_level(&self) -> f64 {
        smooth(self.rise_elapsed, 0.0, RISE_TIME, self.rise_from, self.filled_steps as f64)
    }

    pub fn to_scene(&self) -> Scene {
        let batch = self.batch();
        let pattern = self.patterns[batch];
        // The rail remains visible between batches. At PERIOD every hook is off screen.
        let t = self.batch_time.unwrap_or(PERIOD);
        let show_rail = !matches!(
            self.phase,
            JobPhase::Wrapping | JobPhase::WaitingClick | JobPhase::Opening | JobPhase::Finished
        );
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
            batch,
            batch_time: t,
            hanging: release_times(pattern).map(|release| t < release),
            sway_x: candy_sway(pattern, t),
            falling: Scene::falling_at(pattern, batch, t),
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
            pct_str, self.filled_steps, phase_label, bytes_str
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

    fn advance(st: &mut LiveState, frames: usize) -> Vec<SfxEvent> {
        let mut sounds = Vec::new();
        for _ in 0..frames {
            st.tick(1.0 / 30.0);
            sounds.extend(st.drain_sfx());
        }
        sounds
    }

    fn drops(events: &[SfxEvent]) -> usize {
        events.iter().filter(|&&ev| ev == SfxEvent::Drop).count()
    }

    #[test]
    fn no_motion_until_positive_progress_then_one_complete_batch() {
        let mut st = LiveState::new(false, 0.0, false, 1.8);
        for input in [
            ProgressInput::Exact { done: 0, total: 100 },
            ProgressInput::Percent(0.0),
            ProgressInput::Indeterminate { done: None },
            ProgressInput::Indeterminate { done: Some(0) },
            ProgressInput::Message("connecting".into()),
        ] {
            st.apply_input(input);
            assert!(advance(&mut st, 30).is_empty());
            assert_eq!(st.to_scene().hanging, [false; 4]);
            assert!(st.batch_time.is_none());
        }
        st.apply_input(ProgressInput::Percent(0.1));
        let sounds = advance(&mut st, 120);
        assert_eq!(drops(&sounds), 4);
        assert!(sounds.iter().any(|ev| matches!(ev, SfxEvent::SlideOutLeft | SfxEvent::SlideOutRight)));
        assert_eq!(st.fill_level(), 0.0);
        assert!(st.batch_time.is_none());
        assert!(st.stalled);
        for pct in [0.1, 0.0, 0.1] {
            st.apply_input(ProgressInput::Percent(pct));
            assert!(advance(&mut st, 60).is_empty());
        }
        st.apply_input(ProgressInput::Percent(0.2));
        assert!(!st.stalled);
        assert_eq!(drops(&advance(&mut st, 120)), 4);
    }

    #[test]
    fn liquid_only_rises_on_a_landing_and_catches_up_without_queued_batches() {
        let mut st = LiveState::new(false, 0.0, false, 1.8);
        st.patterns[0] = Pattern::LeftToRight;
        st.apply_input(ProgressInput::Percent(4.99));
        advance(&mut st, 36);
        assert_eq!(st.fill_level(), 0.0);
        st.apply_input(ProgressInput::Percent(5.0));
        advance(&mut st, 5);
        assert_eq!(st.fill_level(), 0.0);
        advance(&mut st, 3);
        assert!((0.0..1.0).contains(&st.fill_level()) && st.fill_level() > 0.0);
        advance(&mut st, 6);
        assert_eq!(st.fill_level(), 1.0);
        st.apply_input(ProgressInput::Percent(42.0));
        assert_eq!(st.fill_level(), 1.0);
        advance(&mut st, 70);
        assert_eq!(st.fill_level(), 8.0);
        assert_eq!(st.batches_started, 1);
        assert!(st.batch_time.is_none());
    }

    #[test]
    fn unknown_total_can_run_more_than_twenty_drops_without_filling() {
        let mut st = LiveState::new(false, 0.0, false, 1.8);
        let mut entries = Vec::new();
        for frame in 1..=600 {
            st.apply_input(ProgressInput::Indeterminate { done: Some(frame) });
            for ev in advance(&mut st, 1) {
                if matches!(ev, SfxEvent::SlideInLeft | SfxEvent::SlideInRight)
                    && st.to_scene().pattern != Pattern::SplitCenter
                    && st.to_scene().pattern != Pattern::Top
                {
                    entries.push(ev);
                }
            }
            assert_eq!(st.fill_level(), 0.0);
            assert!(!st.stalled);
        }
        assert!(st.cycle() >= 1);
        assert!(entries.windows(2).all(|w| w[0] != w[1]));
        advance(&mut st, 120);
        st.apply_input(ProgressInput::Indeterminate { done: Some(600) });
        assert!(advance(&mut st, 120).is_empty());
        st.mark_succeeded();
        assert_eq!(drops(&advance(&mut st, 120)), 4);
        assert_eq!(st.fill_level(), 20.0);
        assert!(st.is_done());
    }

    #[test]
    fn progress_after_the_last_landing_gets_a_fresh_batch() {
        let mut st = LiveState::new(false, 0.0, false, 1.8);
        st.apply_input(ProgressInput::Exact { done: 1, total: 100 });
        assert_eq!(drops(&advance(&mut st, 69)), 4);
        st.apply_input(ProgressInput::Exact { done: 15, total: 100 });
        advance(&mut st, 30);
        assert_eq!(st.fill_level(), 0.0);
        assert_eq!(drops(&advance(&mut st, 110)), 4);
        assert_eq!(st.fill_level(), 3.0);
        assert!(st.batch_time.is_none());
    }

    #[test]
    fn live_patterns_control_hooks_drops_and_sound_independent_of_batch_index() {
        use Pattern::*;
        let mut st = LiveState::new(false, 0.0, false, 1.8);
        st.patterns = [LeftToRight, Top, RightToLeft, SplitCenter, SplitCenter];
        let mut entries = Vec::new();
        let mut falls = [0; BATCHES];
        for frame in 1..=480 {
            st.apply_input(ProgressInput::Exact { done: frame, total: 500 });
            st.tick(1.0 / 30.0);
            let scene = st.to_scene();
            assert_eq!(scene.pattern, st.patterns[scene.batch]);
            if let Some(f) = scene.falling {
                assert_eq!(f.start_dx != 0.0, f.batch >= 3);
                falls[f.batch] |= 1 << f.j;
            }
            for ev in st.drain_sfx() {
                if matches!(ev, SfxEvent::SlideInRight | SfxEvent::SlideInLeft) {
                    entries.push(ev);
                    if scene.batch == 2 {
                        assert!(st.to_scene().hooks(89, 13.0)[0].0 > 44.0);
                    }
                }
            }
        }
        use SfxEvent::{SlideInLeft, SlideInRight};
        assert_eq!(entries, [
            SlideInRight, SlideInRight, SlideInLeft,
            SlideInRight, SlideInLeft, SlideInRight, SlideInLeft,
        ]);
        assert_eq!(falls, [15; BATCHES]);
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
        assert_eq!(st.filled_steps, 10);
        assert_eq!(st.phase, JobPhase::Downloading);
        st.mark_succeeded();
        for _ in 0..300 {
            st.tick(1.0 / 30.0);
        }
        assert_eq!(st.filled_steps, 20);
        assert_eq!(st.phase, JobPhase::Finished);
    }

    #[test]
    fn final_batch_pulls_back_before_slide_and_wrap() {
        let mut st = LiveState::new(false, 0.0, false, 1.8);
        st.patterns[0] = Pattern::LeftToRight;
        st.mark_succeeded();
        let mut saw_pullback = false;
        let mut saw_slide = false;
        for _ in 0..300 {
            st.tick(1.0 / 30.0);
            if st.batch_time.is_some_and(|t| t < crate::motion::RELEASE[3]) {
                continue;
            }
            let x = st.to_scene().hooks(89, 13.0)[3].0;
            if st.phase == JobPhase::Wrapping {
                assert!(saw_pullback && saw_slide);
                assert!(x > 89.0);
                return;
            }
            if x < 43.0 && st.batch_time.unwrap() < EXIT_START {
                assert_eq!(st.filled_steps, TOTAL_STEPS);
                saw_pullback = true;
            }
            if x > 44.0 {
                assert!(st.batch_time.unwrap() >= EXIT_START);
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
        assert_eq!(st.filled_steps, 19);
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
