//! Output helpers. Results go to stdout, everything else to stderr, so pipes stay clean.

use serde::Serialize;
use std::io::Write;

/// One JSON value per line.
pub fn line<T: Serialize>(v: &T) {
    let mut out = std::io::stdout().lock();
    // A closed pipe (`pumice ... | head`) is not an error worth reporting.
    let _ = serde_json::to_writer(&mut out, v);
    let _ = out.write_all(b"\n");
    let _ = out.flush();
}

pub fn pretty<T: Serialize>(v: &T) {
    let mut out = std::io::stdout().lock();
    let _ = serde_json::to_writer_pretty(&mut out, v);
    let _ = out.write_all(b"\n");
}
