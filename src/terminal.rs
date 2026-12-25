use crossterm::cursor::{Hide, MoveTo, Show};
use crossterm::event::{self, DisableMouseCapture, EnableMouseCapture, Event, KeyCode, KeyModifiers, MouseButton, MouseEventKind};
use crossterm::execute;
use crossterm::style::ResetColor;
use crossterm::terminal::{
    Clear, ClearType, EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode,
    enable_raw_mode, size,
};
use std::io::{self, Write};
use std::time::Duration;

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
    None,
    ToggleView,
    ClickAt(u16, u16),
    OpenKey,
    Cancel,
}

pub fn poll_action(timeout: Duration) -> UserAction {
    if !event::poll(timeout).unwrap_or(false) {
        return UserAction::None;
    }
    match event::read() {
        Ok(Event::Key(k)) => {
            if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
                UserAction::Cancel
            } else if k.code == KeyCode::Tab || k.code == KeyCode::Char('v') {
                UserAction::ToggleView
            } else if k.code == KeyCode::Enter || k.code == KeyCode::Char(' ') {
                UserAction::OpenKey
            } else {
                UserAction::None
            }
        }
        Ok(Event::Mouse(m)) => {
            if matches!(m.kind, MouseEventKind::Down(MouseButton::Left)) {
                UserAction::ClickAt(m.column, m.row)
            } else {
                UserAction::None
            }
        }
        _ => UserAction::None,
    }
}

pub fn draw_eshop(lines: &[String], status: &str, cols: u16, rows: u16) -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stderr());
    execute!(out, MoveTo(0, 0), Clear(ClearType::All))?;
    let max_art = rows.saturating_sub(1) as usize;
    let visible_lines = lines.iter().take(max_art);
    let mut row_idx = 0u16;
    for line in visible_lines {
        execute!(out, MoveTo(0, row_idx))?;
        out.write_all(line.as_bytes())?;
        row_idx += 1;
    }
    let status_row = rows.saturating_sub(1);
    execute!(out, MoveTo(0, status_row))?;
    let clipped: String = status.chars().take(cols as usize).collect();
    out.write_all(clipped.as_bytes())?;
    out.write_all(b"\x1b[0m")?;
    out.flush()
}

pub fn draw_raw_view(raw_lines: &[String], status: &str, cols: u16, rows: u16) -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stderr());
    execute!(out, MoveTo(0, 0), Clear(ClearType::All))?;
    let max_lines = rows.saturating_sub(1) as usize;
    let start = raw_lines.len().saturating_sub(max_lines);
    for (idx, line) in raw_lines[start..].iter().enumerate() {
        execute!(out, MoveTo(0, idx as u16))?;
        let clipped: String = line.chars().take(cols as usize).collect();
        out.write_all(clipped.as_bytes())?;
    }
    let status_row = rows.saturating_sub(1);
    execute!(out, MoveTo(0, status_row))?;
    let footer = format!("[RAW OUTPUT]  {status}");
    let clipped: String = footer.chars().take(cols as usize).collect();
    out.write_all(clipped.as_bytes())?;
    out.write_all(b"\x1b[0m")?;
    out.flush()
}

pub fn draw_compact_line(status: &str, cols: u16) -> io::Result<()> {
    let mut out = io::BufWriter::new(io::stderr());
    let clipped: String = status.chars().take(cols.saturating_sub(1) as usize).collect();
    write!(out, "\r\x1b[2K{clipped}")?;
    out.flush()
}
