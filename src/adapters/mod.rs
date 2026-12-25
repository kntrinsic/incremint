pub mod aria2;
pub mod curl;
pub mod ia;
pub mod pipe;
pub mod wget;
pub mod ytdlp;

use crate::state::ProgressInput;
use std::collections::VecDeque;
use std::io::Read;
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::sync::mpsc::Sender;

pub const RAW_RING_CAPACITY: usize = 500;

#[derive(Debug, Default)]
pub struct RawLog {
    lines: VecDeque<String>,
}

impl RawLog {
    pub fn push(&mut self, line: String) {
        if self.lines.len() >= RAW_RING_CAPACITY {
            self.lines.pop_front();
        }
        self.lines.push_back(line);
    }

    pub fn snapshot(&self) -> Vec<String> {
        self.lines.iter().cloned().collect()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterKind {
    Curl,
    Ia,
    YtDlp,
    Aria2,
    Wget,
    Generic,
}

pub fn detect_adapter(program: &str) -> AdapterKind {
    let base = Path::new(program)
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or(program)
        .to_ascii_lowercase();
    match base.as_str() {
        "curl" => AdapterKind::Curl,
        "ia" | "internetarchive" => AdapterKind::Ia,
        "yt-dlp" | "ytdlp" | "youtube-dl" => AdapterKind::YtDlp,
        "aria2c" | "aria2" => AdapterKind::Aria2,
        "wget" | "wget2" => AdapterKind::Wget,
        _ => AdapterKind::Generic,
    }
}

pub fn prepare_args(kind: AdapterKind, args: &[String]) -> (Vec<String>, bool) {
    match kind {
        AdapterKind::Curl => curl::prepare_args(args),
        AdapterKind::Ia => ia::prepare_args(args),
        AdapterKind::YtDlp => (args.to_vec(), true),
        AdapterKind::Aria2 => (args.to_vec(), true),
        AdapterKind::Wget => (args.to_vec(), true),
        AdapterKind::Generic => (args.to_vec(), true),
    }
}

pub fn parse_line(kind: AdapterKind, line: &str) -> Option<ProgressInput> {
    match kind {
        AdapterKind::Curl => curl::parse_line(line),
        AdapterKind::Ia => ia::parse_line(line),
        AdapterKind::YtDlp => ytdlp::parse_line(line),
        AdapterKind::Aria2 => aria2::parse_line(line),
        AdapterKind::Wget => wget::parse_line(line),
        AdapterKind::Generic => parse_generic_pct(line),
    }
}

pub fn parse_generic_pct(line: &str) -> Option<ProgressInput> {
    let bytes = line.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b'%' && i > 0 {
            let mut start = i;
            while start > 0 {
                let c = bytes[start - 1];
                if c.is_ascii_digit() || c == b'.' {
                    start -= 1;
                } else {
                    break;
                }
            }
            if start < i {
                if let Ok(v) = line[start..i].parse::<f64>() {
                    if (0.0..=100.0).contains(&v) {
                        return Some(ProgressInput::Percent(v));
                    }
                }
            }
        }
    }
    None
}

/// Read binary stderr chunks, split on `\r`/`\n`, emit parsed ProgressInput,
/// and keep non-meter lines (plus raw record) in `raw_log`.
pub fn read_stderr_loop<R: Read>(
    mut reader: R,
    kind: AdapterKind,
    tx: Sender<ProgressInput>,
    raw_log: Arc<Mutex<RawLog>>,
) {
    let mut buf = [0u8; 4096];
    let mut pending = Vec::<u8>::with_capacity(512);
    loop {
        match reader.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                for &b in &buf[..n] {
                    if b == b'\r' || b == b'\n' {
                        if !pending.is_empty() {
                            let s = String::from_utf8_lossy(&pending).into_owned();
                            pending.clear();
                            let trimmed = s.trim();
                            if !trimmed.is_empty() {
                                if let Some(ev) = parse_line(kind, trimmed) {
                                    let _ = tx.send(ev);
                                }
                                if let Ok(mut log) = raw_log.lock() {
                                    log.push(s);
                                }
                            }
                        }
                    } else if pending.len() < 4096 {
                        pending.push(b);
                    }
                }
            }
            Err(_) => break,
        }
    }
    if !pending.is_empty() {
        let s = String::from_utf8_lossy(&pending).into_owned();
        let trimmed = s.trim();
        if !trimmed.is_empty() {
            if let Some(ev) = parse_line(kind, trimmed) {
                let _ = tx.send(ev);
            }
            if let Ok(mut log) = raw_log.lock() {
                log.push(s);
            }
        }
    }
}

pub fn parse_size_unit(num_str: &str, unit: &str) -> Option<u64> {
    let v: f64 = num_str.trim().parse().ok()?;
    let mult: f64 = match unit.to_ascii_lowercase().as_str() {
        "" | "b" => 1.0,
        "k" | "kb" => 1_000.0,
        "kib" | "ki" => 1_024.0,
        "m" | "mb" => 1_000_000.0,
        "mib" | "mi" => 1_048_576.0,
        "g" | "gb" => 1_000_000_000.0,
        "gib" | "gi" => 1_073_741_824.0,
        "t" | "tb" => 1_000_000_000_000.0,
        "tib" | "ti" => 1_099_511_627_776.0,
        _ => return None,
    };
    Some((v * mult).round().max(0.0) as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detect_supported_tools() {
        assert_eq!(detect_adapter("curl.exe"), AdapterKind::Curl);
        assert_eq!(detect_adapter("ia"), AdapterKind::Ia);
        assert_eq!(detect_adapter("yt-dlp.exe"), AdapterKind::YtDlp);
        assert_eq!(detect_adapter("aria2c"), AdapterKind::Aria2);
        assert_eq!(detect_adapter("wget2"), AdapterKind::Wget);
    }
}
