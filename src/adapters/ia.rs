use crate::adapters::parse_size_unit;
use crate::state::ProgressInput;

pub fn prepare_args(args: &[String]) -> (Vec<String>, bool) {
    let quiet = args.iter().any(|a| a == "-q" || a == "--quiet" || a == "--dry-run");
    (args.to_vec(), !quiet)
}

/// Parse `ia download` tqdm stderr lines, e.g.:
/// `downloading foo.bin:  42%|████      | 4.20M/10.0M [00:02<00:03, 1.45MB/s]`
pub fn parse_line(line: &str) -> Option<ProgressInput> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    if let Some(pct_pos) = trimmed.find("%|") {
        let before = &trimmed[..pct_pos];
        let mut start = before.len();
        while start > 0 && before.as_bytes()[start - 1].is_ascii_digit() {
            start -= 1;
        }
        if start < before.len() {
            if let Ok(pct) = before[start..].parse::<f64>() {
                if (0.0..=100.0).contains(&pct) {
                    return Some(ProgressInput::Percent(pct));
                }
            }
        }
    }
    // Unknown total tqdm output: `downloading foo.bin: 4.20MB [00:02, 1.45MB/s]`
    if let Some(colon) = trimmed.find(':') {
        let after = trimmed[colon + 1..].trim();
        let token = after.split_whitespace().next()?;
        if let Some(done) = split_num_unit(token) {
            return Some(ProgressInput::Indeterminate { done: Some(done) });
        }
    }
    None
}

fn split_num_unit(tok: &str) -> Option<u64> {
    let idx = tok
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(tok.len());
    if idx == 0 {
        return None;
    }
    let num = &tok[..idx];
    let unit = &tok[idx..];
    if unit.is_empty() {
        return None;
    }
    parse_size_unit(num, unit)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_ia_tqdm_line() {
        let l = "downloading game.cia:  65%|██████▌   | 6.50M/10.0M [00:04<00:02, 1.60MB/s]";
        match parse_line(l) {
            Some(ProgressInput::Percent(p)) => assert!((p - 65.0).abs() < 1e-6),
            other => panic!("unexpected: {other:?}"),
        }
    }
}
