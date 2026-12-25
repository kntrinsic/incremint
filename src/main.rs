mod adapters;
mod config;
mod motion;
mod render;
mod sfx;
mod state;
mod terminal;

use adapters::{RawLog, detect_adapter, pipe, prepare_args, read_stderr_loop};
use config::{AppConfig, CommandKind, UiMode, ViewMode, parse_cli, usage_text};
use render::{demo_scene, gap_for_width, render_to_ansi};
use sfx::{SfxEvent, SfxPlayer};
use state::{JobPhase, LiveState, ProgressInput};
use std::env;
use std::io::{self, IsTerminal, Write};
use std::process::{Command, ExitCode, Stdio};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};
use terminal::{TerminalGuard, UserAction, draw_compact_line, draw_eshop, draw_raw_view, poll_action, term_size};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let parsed = match parse_cli(&args) {
        Ok(p) => p,
        Err(msg) => {
            let _ = writeln!(io::stderr(), "error: {msg}\n\n{}", usage_text());
            return ExitCode::from(2);
        }
    };

    let code = match parsed.command {
        CommandKind::Help => {
            print!("{}", usage_text());
            0
        }
        CommandKind::Demo {
            loop_mode,
            duration,
        } => run_demo(&parsed.config, loop_mode, duration),
        CommandKind::Pipe { total } => run_pipe_mode(&parsed.config, total),
        CommandKind::Wrap { program, args } => run_wrap(&parsed.config, &program, &args),
    };

    ExitCode::from((code & 0xff) as u8)
}

fn should_use_tui(cfg: &AppConfig) -> bool {
    cfg.ui_mode == UiMode::Auto && io::stderr().is_terminal()
}

fn should_use_line(cfg: &AppConfig) -> bool {
    cfg.ui_mode == UiMode::Line && io::stderr().is_terminal()
}

fn hit_gift(rect: Option<(u16, u16, u16, u16)>, col: u16, row: u16) -> bool {
    match rect {
        Some((c0, c1, r0, r1)) => col >= c0 && col <= c1 && row >= r0 && row <= r1,
        None => false,
    }
}

fn run_demo(cfg: &AppConfig, loop_mode: bool, duration: f64) -> i32 {
    if cfg.ui_mode == UiMode::Off {
        return 0;
    }
    let sfx = SfxPlayer::from_dir(cfg.sfx_dir.as_deref(), cfg.sfx_enabled, cfg.sfx_volume);
    let _guard = match TerminalGuard::enter() {
        Ok(g) => g,
        Err(_) => return 1,
    };

    let start = Instant::now();
    let mut last_step = 0usize;
    let mut wrapped_sfx = false;
    let total_demo = 20.5_f64;

    loop {
        let elapsed = start.elapsed().as_secs_f64();
        let done = !loop_mode && elapsed >= duration;
        let phase_t = if done {
            total_demo
        } else {
            (elapsed % duration) / duration * total_demo
        };
        let (cols, rows) = term_size();
        let width = (cols as usize).saturating_sub(1).min(89).max(35);
        let scene = demo_scene(phase_t, width);

        let cur_step = scene.fill_level.floor() as usize;
        if cur_step > last_step {
            last_step = cur_step;
            sfx.play(SfxEvent::Drop);
        }
        if scene.wrap_elapsed.is_some() && !wrapped_sfx {
            wrapped_sfx = true;
            sfx.play(SfxEvent::Wrap);
        }
        if loop_mode && phase_t < 0.2 {
            last_step = 0;
            wrapped_sfx = false;
        }

        if cols >= 36 && rows >= 12 {
            let frame = render_to_ansi(&scene, cols, rows, cfg.theme);
            let status = format!(
                "Demo {:4.1}s / {:4.1}s  (theme: {:?}, Ctrl+C to quit)",
                phase_t, duration, cfg.theme
            );
            let _ = draw_eshop(&frame.lines, &status, cols, rows);
        } else {
            let _ = draw_compact_line(&format!("Demo {:4.1}s", phase_t), cols);
        }

        if done {
            break;
        }
        match poll_action(Duration::from_millis(33)) {
            UserAction::Cancel => return 130,
            _ => {}
        }
    }
    0
}

fn run_pipe_mode(cfg: &AppConfig, total: Option<u64>) -> i32 {
    let (tx, rx) = mpsc::channel();
    let pipe_handle = thread::spawn(move || pipe::run_pipe(total, tx));

    let use_tui = should_use_tui(cfg);
    let use_line = should_use_line(cfg);
    let raw_log = Arc::new(Mutex::new(RawLog::default()));
    let sfx = SfxPlayer::from_dir(cfg.sfx_dir.as_deref(), cfg.sfx_enabled, cfg.sfx_volume);

    let mut exit_code = 0;
    if use_tui || use_line {
        let mut guard = if use_tui {
            TerminalGuard::enter().ok()
        } else {
            None
        };
        let mut state = LiveState::new(
            cfg.click_to_open,
            cfg.auto_open_seconds,
            cfg.no_final_animation,
            cfg.fast_finish_max_secs,
        );
        let mut view = cfg.initial_view;
        let mut last_tick = Instant::now();
        let mut last_gift_rect = None;

        loop {
            drain_inputs(&rx, &mut state);
            if pipe_handle.is_finished() {
                match pipe_handle.join() {
                    Ok(Ok(bytes)) => {
                        if let Some(t) = total {
                            if bytes != t {
                                state.mark_failed();
                                exit_code = 1;
                            } else {
                                state.mark_succeeded();
                            }
                        } else {
                            state.mark_succeeded();
                        }
                    }
                    _ => {
                        state.mark_failed();
                        exit_code = 1;
                    }
                }
                break;
            }

            let now = Instant::now();
            let dt = now.duration_since(last_tick).as_secs_f64();
            last_tick = now;
            state.tick(dt);
            for ev in state.drain_sfx() {
                sfx.play(ev);
            }

            let (cols, rows) = term_size();
            let status = state.summary_line(cols as usize);
            if guard.is_some() && cols >= 36 && rows >= 12 {
                last_gift_rect = render_view(&state, &raw_log, view, cfg, &status, cols, rows);
            } else {
                let _ = draw_compact_line(&status, cols);
            }

            match poll_action(Duration::from_millis(33)) {
                UserAction::Cancel => {
                    state.mark_cancelled();
                    exit_code = 130;
                    break;
                }
                UserAction::ToggleView => {
                    view = if view == ViewMode::Eshop {
                        ViewMode::Raw
                    } else {
                        ViewMode::Eshop
                    };
                }
                UserAction::ClickAt(c, r) => {
                    if state.phase == JobPhase::WaitingClick && hit_gift(last_gift_rect, c, r) {
                        state.trigger_open();
                    }
                }
                UserAction::OpenKey => {
                    if state.phase == JobPhase::WaitingClick {
                        state.trigger_open();
                    }
                }
                UserAction::None => {}
            }
        }
        // Finish post-success wrap / click-to-open animation if succeeded
        if exit_code == 0 && !state.is_done() && guard.is_some() {
            finish_animation_loop(&mut state, &raw_log, &mut view, cfg, &sfx, &mut last_gift_rect);
        }
        if let Some(g) = &mut guard {
            g.leave();
        }
        exit_code
    } else {
        match pipe_handle.join() {
            Ok(Ok(bytes)) => {
                if let Some(t) = total {
                    if bytes != t {
                        return 1;
                    }
                }
                0
            }
            _ => 1,
        }
    }
}

fn run_wrap(cfg: &AppConfig, program: &str, args: &[String]) -> i32 {
    let kind = detect_adapter(program);
    let use_tui = should_use_tui(cfg);
    let use_line = should_use_line(cfg);

    let (prepared_args, adapter_ok) = if use_tui || use_line {
        prepare_args(kind, args)
    } else {
        (args.to_vec(), false)
    };

    // Transparent pass-through when UI is disabled or args are unsafe to wrap.
    if !adapter_ok || (!use_tui && !use_line) {
        return run_passthrough(program, args);
    }

    let mut cmd = Command::new(program);
    cmd.args(&prepared_args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::piped());

    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            let _ = writeln!(io::stderr(), "incremint: failed to run '{program}': {e}");
            return if e.kind() == io::ErrorKind::NotFound {
                127
            } else {
                126
            };
        }
    };

    let (tx, rx) = mpsc::channel();
    let raw_log = Arc::new(Mutex::new(RawLog::default()));
    let stderr_handle = child.stderr.take().map(|err| {
        let log_clone = Arc::clone(&raw_log);
        thread::spawn(move || read_stderr_loop(err, kind, tx, log_clone))
    });

    let sfx = SfxPlayer::from_dir(cfg.sfx_dir.as_deref(), cfg.sfx_enabled, cfg.sfx_volume);
    let mut guard = if use_tui {
        TerminalGuard::enter().ok()
    } else {
        None
    };

    let mut state = LiveState::new(
        cfg.click_to_open,
        cfg.auto_open_seconds,
        cfg.no_final_animation,
        cfg.fast_finish_max_secs,
    );
    let mut view = cfg.initial_view;
    let mut last_tick = Instant::now();
    let mut last_gift_rect = None;
    let mut child_exit: Option<i32> = None;
    let mut cancelled = false;

    loop {
        drain_inputs(&rx, &mut state);

        if child_exit.is_none() {
            match child.try_wait() {
                Ok(Some(status)) => {
                    let code = status.code().unwrap_or(1);
                    child_exit = Some(code);
                    if let Some(h) = stderr_handle {
                        let _ = h.join();
                    }
                    drain_inputs(&rx, &mut state);
                    if code == 0 && !cancelled {
                        state.mark_succeeded();
                    } else {
                        state.mark_failed();
                    }
                    break;
                }
                Ok(None) => {}
                Err(_) => {
                    child_exit = Some(1);
                    state.mark_failed();
                    break;
                }
            }
        }

        let now = Instant::now();
        let dt = now.duration_since(last_tick).as_secs_f64();
        last_tick = now;
        state.tick(dt);
        for ev in state.drain_sfx() {
            sfx.play(ev);
        }

        let (cols, rows) = term_size();
        let status = state.summary_line(cols as usize);
        if guard.is_some() && cols >= 36 && rows >= 12 {
            last_gift_rect = render_view(&state, &raw_log, view, cfg, &status, cols, rows);
        } else {
            let _ = draw_compact_line(&status, cols);
        }

        match poll_action(Duration::from_millis(33)) {
            UserAction::Cancel => {
                cancelled = true;
                let _ = child.kill();
                let status = child.wait().ok();
                child_exit = Some(status.and_then(|s| s.code()).unwrap_or(130));
                state.mark_cancelled();
                break;
            }
            UserAction::ToggleView => {
                view = if view == ViewMode::Eshop {
                    ViewMode::Raw
                } else {
                    ViewMode::Eshop
                };
            }
            UserAction::ClickAt(c, r) => {
                if state.phase == JobPhase::WaitingClick && hit_gift(last_gift_rect, c, r) {
                    state.trigger_open();
                }
            }
            UserAction::OpenKey => {
                if state.phase == JobPhase::WaitingClick {
                    state.trigger_open();
                }
            }
            UserAction::None => {}
        }
    }

    let final_code = child_exit.unwrap_or(1);

    // After success, finish landing + wrapping + click-to-open animation
    if final_code == 0 && !cancelled && guard.is_some() && !state.is_done() {
        finish_animation_loop(&mut state, &raw_log, &mut view, cfg, &sfx, &mut last_gift_rect);
    }

    // Leave Alternate Screen so the gift disappears, then print captured raw output.
    if let Some(g) = &mut guard {
        g.leave();
    } else if use_line {
        let _ = writeln!(io::stderr());
    }

    if let Ok(log) = raw_log.lock() {
        let mut stderr = io::stderr().lock();
        for line in log.snapshot() {
            let _ = writeln!(stderr, "{line}");
        }
    }

    final_code
}

fn finish_animation_loop(
    state: &mut LiveState,
    raw_log: &Arc<Mutex<RawLog>>,
    view: &mut ViewMode,
    cfg: &AppConfig,
    sfx: &SfxPlayer,
    last_gift_rect: &mut Option<(u16, u16, u16, u16)>,
) {
    let mut last_tick = Instant::now();
    while !state.is_done() {
        let now = Instant::now();
        let dt = now.duration_since(last_tick).as_secs_f64();
        last_tick = now;
        state.tick(dt);
        for ev in state.drain_sfx() {
            sfx.play(ev);
        }
        let (cols, rows) = term_size();
        let status = state.summary_line(cols as usize);
        if cols >= 36 && rows >= 12 {
            *last_gift_rect = render_view(state, raw_log, *view, cfg, &status, cols, rows);
        } else {
            let _ = draw_compact_line(&status, cols);
        }
        match poll_action(Duration::from_millis(33)) {
            UserAction::Cancel => {
                state.mark_cancelled();
                break;
            }
            UserAction::ToggleView => {
                *view = if *view == ViewMode::Eshop {
                    ViewMode::Raw
                } else {
                    ViewMode::Eshop
                };
            }
            UserAction::ClickAt(c, r) => {
                if state.phase == JobPhase::WaitingClick && hit_gift(*last_gift_rect, c, r) {
                    state.trigger_open();
                }
            }
            UserAction::OpenKey => {
                if state.phase == JobPhase::WaitingClick {
                    state.trigger_open();
                }
            }
            UserAction::None => {}
        }
    }
}

fn render_view(
    state: &LiveState,
    raw_log: &Arc<Mutex<RawLog>>,
    view: ViewMode,
    cfg: &AppConfig,
    status: &str,
    cols: u16,
    rows: u16,
) -> Option<(u16, u16, u16, u16)> {
    match view {
        ViewMode::Eshop => {
            let width = (cols as usize).saturating_sub(1).min(89).max(35);
            let gap = gap_for_width(width);
            let scene = state.to_scene(width, gap);
            let frame = render_to_ansi(&scene, cols, rows, cfg.theme);
            let _ = draw_eshop(&frame.lines, status, cols, rows);
            frame.gift_rect
        }
        ViewMode::Raw => {
            let lines = raw_log
                .lock()
                .map(|l| l.snapshot())
                .unwrap_or_default();
            let _ = draw_raw_view(&lines, status, cols, rows);
            None
        }
    }
}

fn drain_inputs(rx: &Receiver<ProgressInput>, state: &mut LiveState) {
    while let Ok(ev) = rx.try_recv() {
        state.apply_input(ev);
    }
}

fn run_passthrough(program: &str, args: &[String]) -> i32 {
    match Command::new(program)
        .args(args)
        .stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit())
        .status()
    {
        Ok(s) => s.code().unwrap_or(1),
        Err(e) => {
            let _ = writeln!(io::stderr(), "incremint: failed to run '{program}': {e}");
            if e.kind() == io::ErrorKind::NotFound {
                127
            } else {
                126
            }
        }
    }
}
