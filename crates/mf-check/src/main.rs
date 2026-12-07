//! `mfcheck`: headless checks for MediaForm (plans/04-quality.md §5.1).

mod doctor;
#[allow(dead_code)] // frame counting and capture are used by the corpus oracles (M0.4)
mod offscreen;
mod util;

use std::path::PathBuf;

const USAGE: &str = "usage: mfcheck <command> [options]

commands:
  doctor [--json <file>]      engine and graphics facts, FFI layout check, start-up timing";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut json: Option<PathBuf> = None;
    let mut rest = Vec::new();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--json" if i + 1 < args.len() => {
                json = Some(PathBuf::from(&args[i + 1]));
                i += 1;
            }
            other => rest.push(other.to_string()),
        }
        i += 1;
    }
    let code = match rest.first().map(String::as_str) {
        Some("doctor") => doctor::run(json.as_deref()),
        _ => {
            eprintln!("{USAGE}");
            2
        }
    };
    std::process::exit(code);
}
