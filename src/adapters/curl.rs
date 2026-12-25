use crate::state::ProgressInput;

/// Check if curl arguments are safe to wrap with `--progress-bar`.
/// Returns `(prepared_args, can_display_ui)`.
pub fn prepare_args(args: &[String]) -> (Vec<String>, bool) {
    let mut has_progress_bar = false;
    let mut has_output_file = false;
    let mut url_count = 0usize;
    let mut i = 0;

    while i < args.len() {
        let a = args[i].as_str();
        match a {
            "-s" | "--silent" | "--no-progress-meter" | "--stderr" | "-w" | "--write-out"
            | "-K" | "--config" | "--next" | "-Z" | "--parallel" => {
                return (args.to_vec(), false);
            }
            "-#" | "--progress-bar" => {
                has_progress_bar = true;
            }
            "-O" | "--remote-name" => {
                has_output_file = true;
            }
            "-o" | "--output" => {
                if let Some(next) = args.get(i + 1) {
                    if next == "-" {
                        return (args.to_vec(), false);
                    }
                    has_output_file = true;
                    i += 1;
                } else {
                    return (args.to_vec(), false);
                }
            }
            _ if a.starts_with('-') && !a.starts_with("--") && a.len() > 2 => {
                // Bundled short flags like -fL, -fsSL, -sO
                for ch in a[1..].chars() {
                    match ch {
                        's' | 'w' | 'K' | 'Z' => return (args.to_vec(), false),
                        '#' => has_progress_bar = true,
                        'O' => has_output_file = true,
                        _ => {}
                    }
                }
            }
            _ if !a.starts_with('-') => {
                url_count += 1;
            }
            _ => {}
        }
        i += 1;
    }

    if url_count != 1 {
        return (args.to_vec(), false);
    }

    let mut out = args.to_vec();
    if !has_progress_bar && has_output_file {
        // Keep `-q` / `--disable` at position 0 if present.
        let insert_at = if out
            .first()
            .map_or(false, |x| x == "-q" || x == "--disable")
        {
            1
        } else {
            0
        };
        out.insert(insert_at, "--progress-bar".to_string());
    } else if !has_progress_bar && !has_output_file {
        // If stdout goes to terminal without -o, avoid corrupting stdout.
        let insert_at = if out
            .first()
            .map_or(false, |x| x == "-q" || x == "--disable")
        {
            1
        } else {
            0
        };
        out.insert(insert_at, "--progress-bar".to_string());
    }
    (out, true)
}

/// Parse curl `--progress-bar` (`-#`) output lines, including chunked spinner.
pub fn parse_line(line: &str) -> Option<ProgressInput> {
    let trimmed = line.trim();
    if trimmed.is_empty() {
        return None;
    }
    // Chunked / unknown-size spinner patterns from curl -#
    if trimmed.contains("#O=") || trimmed.contains("O=-#") || trimmed.contains("=#=#") {
        return Some(ProgressInput::Indeterminate { done: None });
    }
    // Standard curl -# bar: only `#`, spaces, and trailing `XX.X%`
    if let Some(rest) = trimmed.strip_suffix('%') {
        let mut idx = rest.len();
        while idx > 0 {
            let b = rest.as_bytes()[idx - 1];
            if b.is_ascii_digit() || b == b'.' {
                idx -= 1;
            } else {
                break;
            }
        }
        if idx < rest.len() {
            let prefix = rest[..idx].trim();
            if prefix.is_empty() || prefix.bytes().all(|b| b == b'#' || b == b' ') {
                if let Ok(pct) = rest[idx..].parse::<f64>() {
                    if (0.0..=100.0).contains(&pct) {
                        return Some(ProgressInput::Percent(pct));
                    }
                }
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn curl_bar_and_spinner_parsing() {
        match parse_line("###########                                  25.4%") {
            Some(ProgressInput::Percent(p)) => assert!((p - 25.4).abs() < 1e-6),
            other => panic!("unexpected: {other:?}"),
        }
        assert!(matches!(
            parse_line("-=#O=-#     #    #"),
            Some(ProgressInput::Indeterminate { .. })
        ));
        assert!(parse_line("curl: (22) 50% error text").is_none());
    }

    #[test]
    fn curl_keeps_q_first_and_skips_silent() {
        let args = vec![
            "-q".into(),
            "-fL".into(),
            "-o".into(),
            "a.bin".into(),
            "https://example.org/a".into(),
        ];
        let (out, ok) = prepare_args(&args);
        assert!(ok);
        assert_eq!(out[0], "-q");
        assert_eq!(out[1], "--progress-bar");

        let silent = vec!["-s".into(), "https://example.org/a".into()];
        let (_, ok2) = prepare_args(&silent);
        assert!(!ok2);
    }
}
