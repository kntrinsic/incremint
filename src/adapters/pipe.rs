use crate::state::ProgressInput;
use std::io::{self, Read, Write};
use std::sync::mpsc::Sender;

/// Transparent binary pipe filter (`stdin` -> `stdout`), reporting written bytes.
pub fn run_pipe(total: Option<u64>, tx: Sender<ProgressInput>) -> io::Result<u64> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut reader = stdin.lock();
    let mut writer = stdout.lock();
    let mut buf = [0u8; 32 * 1024];
    let mut written_total: u64 = 0;

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        writer.write_all(&buf[..n])?;
        written_total += n as u64;
        let ev = match total {
            Some(t) if t > 0 => ProgressInput::Exact {
                done: written_total,
                total: t,
            },
            _ => ProgressInput::Indeterminate {
                done: Some(written_total),
            },
        };
        let _ = tx.send(ev);
    }
    writer.flush()?;
    Ok(written_total)
}
