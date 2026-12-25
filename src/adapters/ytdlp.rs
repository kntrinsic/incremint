use crate::adapters::parse_size_unit;
use crate::state::ProgressInput;

/// Parse standard yt-dlp progress line, e.g.:
/// `[download]  42.3% of   12.34MiB at  2.50MiB/s ETA 00:03`
pub fn parse_line(line: &str) -> Option<ProgressInput> {
    let trimmed = line.trim();
    let rest = trimmed.strip_prefix("[download]")?.trim();
    let first = rest.split_whitespace().next()?;
    if let Some(num) = first.strip_suffix('%') {
        if let Ok(pct) = num.parse::<f64>() {
            if (0.0..=100.0).contains(&pct) {
                return Some(ProgressInput::Percent(pct));
            }
        }
    }
    if let Some(done) = split_num_unit(first) {
        return Some(ProgressInput::Indeterminate { done: Some(done) });
    }
    None
}

fn split_num_unit(tok: &str) -> Option<u64> {
    let idx = tok.find(|c: char| !c.is_ascii_digit() && c != '.')?;
    if idx == 0 {
        return None;
    }
    parse_size_unit(&tok[..idx], &tok[idx..])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ytdlp_pct() {
        match parse_line("[download]  42.3% of   12.34MiB at  2.50MiB/s ETA 00:03") {
            Some(ProgressInput::Percent(p)) => assert!((p - 42.3).abs() < 1e-6),
            other => panic!("unexpected: {other:?}"),
        }
    }
}
