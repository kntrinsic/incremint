use crate::adapters::parse_size_unit;
use crate::state::ProgressInput;

/// Parse aria2c progress line, e.g.:
/// `[#1abc2d 12MiB/100MiB(12%) CN:4 DL:5.2MiB ETA:16s]`
pub fn parse_line(line: &str) -> Option<ProgressInput> {
    let trimmed = line.trim();
    if !trimmed.starts_with("[#") {
        return None;
    }
    for tok in trimmed.split_whitespace() {
        if let Some((left, right)) = tok.split_once('/') {
            let right_size = right.split('(').next().unwrap_or(right);
            if let (Some(done), Some(total)) = (split_num_unit(left), split_num_unit(right_size)) {
                if total > 0 {
                    return Some(ProgressInput::Exact { done, total });
                }
                return Some(ProgressInput::Indeterminate { done: Some(done) });
            }
        }
    }
    if let (Some(lp), Some(rp)) = (trimmed.find('('), trimmed.find("%)")) {
        if lp + 1 < rp {
            if let Ok(pct) = trimmed[lp + 1..rp].parse::<f64>() {
                if (0.0..=100.0).contains(&pct) {
                    return Some(ProgressInput::Percent(pct));
                }
            }
        }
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
    fn parse_aria2_exact() {
        match parse_line("[#1abc2d 12MiB/100MiB(12%) CN:4 DL:5.2MiB ETA:16s]") {
            Some(ProgressInput::Exact { done, total }) => {
                assert_eq!(done, 12 * 1_048_576);
                assert_eq!(total, 100 * 1_048_576);
            }
            other => panic!("unexpected: {other:?}"),
        }
    }
}
