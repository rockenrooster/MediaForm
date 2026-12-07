//! `mfcheck`: headless checks for MediaForm (plans/04-quality.md §5.1).

mod doctor;
#[allow(dead_code)] // capture is used by the corpus oracles (M0.4)
mod offscreen;
mod play;
mod util;

fn flag_value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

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
        Some("play") if rest.len() >= 2 => {
            let seconds = flag_value(&rest, "--seconds")
                .and_then(|v| v.parse().ok())
                .unwrap_or(10.0);
            let hw = !rest.iter().any(|a| a == "--sw");
            let w = flag_value(&rest, "--width")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1280);
            let h = flag_value(&rest, "--height")
                .and_then(|v| v.parse().ok())
                .unwrap_or(720);
            play::run(std::path::Path::new(&rest[1]), seconds, hw, (w, h))
        }
        _ => {
            eprintln!("{USAGE}");
            2
        }
    };
    std::process::exit(code);
}
