//! `mfcheck`: headless checks for MediaForm (plans/04-quality.md §5.1).

mod corpus;
mod doctor;
mod firstframe;
mod fuzz;
mod mfdecode;
mod offscreen;
mod photospike;
mod play;
mod shot;
mod smtc_probe;
mod thumbs;
mod ui;
mod updatehost;
mod util;
mod wav;

fn flag_value<'a>(args: &'a [String], name: &str) -> Option<&'a str> {
    args.iter()
        .position(|a| a == name)
        .and_then(|i| args.get(i + 1))
        .map(String::as_str)
}

use std::path::PathBuf;

const USAGE: &str = "usage: mfcheck <command> [options]

commands:
  doctor [--json <file>]      engine and graphics facts, FFI layout check, start-up timing
  play <file> [--seconds N] [--sw]   real-time offscreen playback, frame counters
  corpus [--hw] [--filter id] [--json <file>]   every corpus row through the oracles
  firstframe [--runs N] [--away-secs N] [--env K=V] -- <exe> [args]   time to the first frame, off-screen
  launch [--watch-ms N] [--away-secs N] [--env K=V] -- <exe> [args]   start a player off-screen, no focus; pid=
  ui run <case.json | folder>... [--jobs N] [--exe <path>] [--json <file>]   interface cases, off-screen
  ui soak (--minutes N | --opens N | --every) [--exe <path>]   long runs; --every opens each corpus file once
  fuzz --seconds N --seed S   random engine commands; invariants of plans/04-quality.md 5.1
  smtc-probe                  the media overlay session of an off-screen instance
  thumbs [--dir <folder of MediaForm.exe and mf_thumbs.dll>]   Explorer's thumbnails, every type MediaForm draws
  thumbs --shell <file>...    the thumbnails Explorer has for these files on this PC
  update-host --root <dir> [--port N] [--throttle bytes/s] [--log file]   the update drill's release host";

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
        Some("firstframe") => firstframe::run(&args[1..]),
        Some("launch") => firstframe::launch(&args[1..]),
        Some("photo-spike") => photospike::run(&args[1..]),
        Some("photo-convert") => photospike::convert(&args[1..]),
        Some("ui") if rest.get(1).map(String::as_str) == Some("soak") => ui::soak(&rest[2..]),
        Some("ui") => ui::run(&rest[1..], json.as_deref()),
        Some("smtc-probe") => smtc_probe::run(&ui::repo_root()),
        Some("thumbs") if rest.get(1).map(String::as_str) == Some("--shell") => {
            let files: Vec<PathBuf> = rest[2..].iter().map(PathBuf::from).collect();
            thumbs::shell(&files)
        }
        Some("thumbs") => {
            let dir = flag_value(&rest, "--dir")
                .map(PathBuf::from)
                .unwrap_or_else(|| util::built_app().parent().map(PathBuf::from).unwrap_or_default());
            let corpus = corpus::find_corpus_dir(flag_value(&rest, "--corpus").map(std::path::Path::new));
            thumbs::run(&dir, &corpus)
        }
        Some("update-host") => match flag_value(&rest, "--root") {
            Some(root) => updatehost::run(
                std::path::Path::new(root),
                flag_value(&rest, "--port")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(8123),
                flag_value(&rest, "--throttle").and_then(|v| v.parse().ok()),
                flag_value(&rest, "--log").map(std::path::PathBuf::from),
            ),
            None => {
                eprintln!(
                    "usage: mfcheck update-host --root <dir> [--port N] [--throttle bytes/s] [--log file]"
                );
                2
            }
        },
        Some("fuzz") => {
            let dir = corpus::find_corpus_dir(flag_value(&rest, "--corpus").map(std::path::Path::new));
            let seconds = flag_value(&rest, "--seconds")
                .and_then(|v| v.parse().ok())
                .unwrap_or(60.0);
            let seed = flag_value(&rest, "--seed")
                .and_then(|v| v.parse().ok())
                .unwrap_or(1);
            if let Some(n) = flag_value(&rest, "--churn").and_then(|v| v.parse().ok()) {
                std::process::exit(fuzz::churn(n));
            }
            if let Some(n) = flag_value(&rest, "--every").and_then(|v| v.parse().ok()) {
                std::process::exit(fuzz::every(&dir, n));
            }
            match flag_value(&rest, "--repro").and_then(|v| v.parse().ok()) {
                Some(n) => fuzz::repro(&dir, n),
                None => fuzz::run(
                    &dir,
                    seconds,
                    seed,
                    flag_value(&rest, "--only"),
                    rest.iter().any(|a| a == "--repeat"),
                ),
            }
        }
        Some("mfdecode") => {
            let dir = corpus::find_corpus_dir(flag_value(&rest, "--corpus").map(std::path::Path::new));
            mfdecode::run(&dir, json.as_deref())
        }
        Some("corpus") => {
            let dir = corpus::find_corpus_dir(flag_value(&rest, "--corpus").map(std::path::Path::new));
            let filter = flag_value(&rest, "--filter");
            let hw = rest.iter().any(|a| a == "--hw");
            corpus::run(&dir, filter, hw, json.as_deref())
        }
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
