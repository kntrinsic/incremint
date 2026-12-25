use crate::adapters::parse_generic_pct;
use crate::state::ProgressInput;

/// Parse wget / wget2 progress lines (e.g. `foo.bin   37%[======>   ]  1.23M  2.40MB/s`).
pub fn parse_line(line: &str) -> Option<ProgressInput> {
    let trimmed = line.trim();
    if trimmed.contains('%') {
        return parse_generic_pct(trimmed);
    }
    None
}
