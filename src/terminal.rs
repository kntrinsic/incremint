use crossterm::cursor::{Hide, Show};
use crossterm::event::{
    self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyModifiers, MouseButton,
    MouseEventKind,
};
use crossterm::execute;
use crossterm::style::ResetColor;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode, size,
};
use std::io::{self, Write};
use std::time::{Duration, Instant};

pub struct TerminalGuard {
    active: bool,
}

impl TerminalGuard {
    pub fn enter() -> io::Result<Self> {
        let mut stderr = io::stderr();
        enable_raw_mode()?;
        if let Err(e) = execute!(stderr, EnterAlternateScreen, EnableMouseCapture, Hide) {
            let _ = disable_raw_mode();
            return Err(e);
        }
        Ok(Self { active: true })
    }

    pub fn leave(&mut self) {
        if self.active {
            self.active = false;
            let mut stderr = io::stderr();
            let _ = execute!(
                stderr,
                ResetColor,
                Show,
                DisableMouseCapture,
                LeaveAlternateScreen
            );
            let _ = disable_raw_mode();
            let _ = stderr.flush();
        }
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        self.leave();
    }
}

pub fn term_size() -> (u16, u16) {
    size().unwrap_or((80, 24))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UserAction {
    ToggleView,
    ClickAt(u16, u16),
    OpenKey,
    Cancel,
}

/// Poll and drain all queued input events until `deadline` for steady frame pacing.
pub fn poll_actions_until(deadline: Instant) -> Vec<UserAction> {
    let mut actions = Vec::new();
    loop {
        let now = Instant::now();
        let wait = if now >= deadline {
            Duration::ZERO
        } else {
            deadline.duration_since(now)
        };
        if !event::poll(wait).unwrap_or(false) {
            break;
        }
        match event::read() {
            Ok(Event::Key(k)) => {
                if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
                    actions.push(UserAction::Cancel);
                    break;
                } else if k.code == KeyCode::Tab || k.code == KeyCode::Char('v') {
                    actions.push(UserAction::ToggleView);
                } else if k.code == KeyCode::Enter || k.code == KeyCode::Char(' ') {
                    actions.push(UserAction::OpenKey);
                }
            }
            Ok(Event::Mouse(m)) => {
                if matches!(m.kind, MouseEventKind::Down(MouseButton::Left)) {
                    actions.push(UserAction::ClickAt(m.column, m.row));
                }
            }
            _ => {}
        }
        if Instant::now() >= deadline {
            break;
        }
    }
    actions
}

/// Flicker-free synchronized frame writer using a single `write_all` + `flush`.
pub struct FrameWriter {
    buf: String,
    last_cols: u16,
    last_rows: u16,
}

impl FrameWriter {
    pub fn new() -> Self {
        Self {
            buf: String::with_capacity(16 * 1024),
            last_cols: 0,
            last_rows: 0,
        }
    }

    pub fn draw_eshop(
        &mut self,
        lines: &[String],
        status: &str,
        cols: u16,
        rows: u16,
    ) -> io::Result<()> {
        self.buf.clear();
        // Synchronized Output start (prevents tearing/flicker on Windows Terminal, Ghostty, etc.)
        self.buf.push_str("\x1b[?2026h");
        if cols != self.last_cols || rows != self.last_rows {
            self.last_cols = cols;
            self.last_rows = rows;
            self.buf.push_str("\x1b[2J");
        }
        self.buf.push_str("\x1b[H");

        let max_art = rows.saturating_sub(1) as usize;
        for row_idx in 0..max_art {
            if let Some(line) = lines.get(row_idx) {
                self.buf.push_str(line);
            }
            self.buf.push_str("\x1b[0m\x1b[K\r\n");
        }

        let clipped_len = status.chars().count().min(cols.saturating_sub(1) as usize);
        for ch in status.chars().take(clipped_len) {
            self.buf.push(ch);
        }
        self.buf.push_str("\x1b[0m\x1b[K\x1b[?2026l");

        let mut stderr = io::stderr().lock();
        stderr.write_all(self.buf.as_bytes())?;
        stderr.flush()
    }

    pub fn draw_raw_view(
        &mut self,
        raw_lines: &[String],
        status: &str,
        cols: u16,
        rows: u16,
    ) -> io::Result<()> {
        self.buf.clear();
        self.buf.push_str("\x1b[?2026h");
        if cols != self.last_cols || rows != self.last_rows {
            self.last_cols = cols;
            self.last_rows = rows;
            self.buf.push_str("\x1b[2J");
        }
        self.buf.push_str("\x1b[H");

        let max_lines = rows.saturating_sub(1) as usize;
        let start = raw_lines.len().saturating_sub(max_lines);
        let max_cols = cols.saturating_sub(1) as usize;
        for row_idx in 0..max_lines {
            if let Some(line) = raw_lines.get(start + row_idx) {
                for ch in line.chars().take(max_cols) {
                    self.buf.push(ch);
                }
            }
            self.buf.push_str("\x1b[0m\x1b[K\r\n");
        }

        let footer = format!("[RAW OUTPUT]  {status}");
        for ch in footer.chars().take(max_cols) {
            self.buf.push(ch);
        }
        self.buf.push_str("\x1b[0m\x1b[K\x1b[?2026l");

        let mut stderr = io::stderr().lock();
        stderr.write_all(self.buf.as_bytes())?;
        stderr.flush()
    }
}

pub fn draw_compact_line(status: &str, cols: u16) -> io::Result<()> {
    let mut stderr = io::stderr().lock();
    let mut buf = String::with_capacity(cols as usize + 16);
    buf.push_str("\r\x1b[2K");
    for ch in status.chars().take(cols.saturating_sub(1) as usize) {
        buf.push(ch);
    }
    stderr.write_all(buf.as_bytes())?;
    stderr.flush()
}
