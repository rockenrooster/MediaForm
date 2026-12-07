//! `mfcheck doctor`: engine and graphics facts, the FFI layout check, and the start-up timing
//! breakdown with a cold and a warm shader cache (plans/01-engine.md §3, §8; gate G0.2).

use std::path::Path;
use std::time::{Duration, Instant};

use mf_core::{EngineConfig, start_core};
use mf_engine::{EndReason, Event, Format, Node, Renderer, loader};

use crate::offscreen::OffscreenRenderer;
use crate::util::{self, Report};

pub fn run(json_out: Option<&Path>) -> i32 {
    let mut r = Report::new();

    let t = Instant::now();
    match loader::load(&[]) {
        Ok(_) => {
            let info = loader::info().expect("loaded");
            r.ok(
                "engine load",
                format!(
                    "{} (client API {}.{}) in {:.1} ms",
                    info.path.display(),
                    info.api_version.0,
                    info.api_version.1,
                    t.elapsed().as_secs_f64() * 1000.0
                ),
            );
        }
        Err(e) => {
            r.fail("engine load", e.to_string());
            return finish(&r, json_out);
        }
    }

    let cold = util::fresh_scratch("doctor-shader-cache");
    let watch = util::fresh_scratch("doctor-watch-later");
    let mut cfg = EngineConfig::new(watch, cold.clone(), util::scratch("doctor-shots"));
    // Checks never play through the speakers (owner request, DEC-023).
    cfg.extra.push(("ao".into(), "null".into()));
    cfg.resume = false;
    cfg.queue_folder = false;
    let started = match start_core(&cfg, Some("v")) {
        Ok(s) => s,
        Err(e) => {
            r.fail("engine start", e.to_string());
            return finish(&r, json_out);
        }
    };
    let h = started.handle.clone();
    r.ok(
        "engine start",
        format!(
            "create {:.1} ms, options {:.1} ms, initialize {:.1} ms",
            started.timings.create_ms, started.timings.options_ms, started.timings.initialize_ms
        ),
    );
    for (name, err) in &started.rejected {
        r.info("option not accepted", format!("{name}: {err}"));
    }

    // Start-up log lines (requested at level "v" before initialisation).
    let mut log_lines = Vec::new();
    while let Some(ev) = h.wait_event(0.0) {
        if let Event::LogMessage { prefix, text, .. } = ev {
            log_lines.push(format!("[{prefix}] {}", text.trim_end()));
        }
    }
    r.check(
        "log messages",
        !log_lines.is_empty(),
        format!("{} start-up lines received", log_lines.len()),
    );
    if let Some(line) = log_lines.iter().find(|l| l.contains("List of enabled features")) {
        r.info(
            "enabled features",
            line.split("features:").nth(1).unwrap_or(line).trim(),
        );
    }
    for prop in ["mpv-version", "ffmpeg-version", "libass-version"] {
        match h.get_property_string(prop) {
            Ok(v) => r.info(prop, v),
            Err(e) => r.info(prop, format!("unavailable ({e})")),
        }
    }
    if let Ok(cfgtext) = h.get_property_string("mpv-configuration") {
        let gpl = cfgtext.split_whitespace().any(|w| w == "-Dgpl=true");
        r.info(
            "mpv-configuration",
            if cfgtext.len() > 300 {
                format!("{}…", &cfgtext[..300])
            } else {
                cfgtext.clone()
            },
        );
        r.info(
            "licence",
            if gpl {
                "GPL build"
            } else {
                "no -Dgpl=true in the configuration"
            },
        );
    }

    // FFI layout: nested node round trip through a property.
    let nested = Node::Map(vec![
        ("text".into(), Node::str("MediaForm é 日本")),
        (
            "list".into(),
            Node::Array(vec![Node::Int64(-42), Node::Double(0.25), Node::Flag(true)]),
        ),
        ("inner".into(), Node::Map(vec![("k".into(), Node::str("v"))])),
    ]);
    let rt = h
        .set_property("user-data/mediaform/selftest", &nested)
        .and_then(|_| h.get_property("user-data/mediaform/selftest"));
    match rt {
        Ok(back) => r.check("layout: node round trip", back == nested, format!("{back:?}")),
        Err(e) => r.fail("layout: node round trip", e.to_string()),
    }

    // Observers deliver mpv_event_property.
    let observed = Node::Array(vec![Node::str("a"), Node::Int64(7)]);
    let obs = h
        .observe_property(77, "user-data/mediaform/observed", Format::Node)
        .and_then(|_| h.set_property("user-data/mediaform/observed", &observed));
    if let Err(e) = obs {
        r.fail("layout: property event", e.to_string());
    } else {
        let got = util::wait_for(
            &h,
            Duration::from_secs(3),
            |_| {},
            |ev| match ev {
                Event::PropertyChange { reply: 77, value, .. } if *value == observed => Some(value.clone()),
                _ => None,
            },
        );
        r.check("layout: property event", got.is_some(), format!("{got:?}"));
    }

    // Command results come back as nodes.
    match h.command_node(&Node::command(&["expand-path", "~~home/"])) {
        Ok(Node::String(s)) => r.ok(
            "layout: command result",
            format!("expand-path returned a string ({} chars)", s.len()),
        ),
        Ok(other) => r.fail("layout: command result", format!("{other:?}")),
        Err(e) => r.fail("layout: command result", e.to_string()),
    }

    // mpv_event_end_file: a missing file ends with an error.
    let missing = util::scratch("doctor").join("does-not-exist.mkv");
    let _ = h.command_async(1, &["loadfile", &util::path_str(&missing)]);
    let end = util::wait_for(
        &h,
        Duration::from_secs(5),
        |_| {},
        |ev| match ev {
            Event::EndFile { reason, error, .. } => Some((*reason, *error)),
            _ => None,
        },
    );
    r.check(
        "layout: end-file event",
        matches!(end, Some((EndReason::Error, e)) if e < 0),
        format!("{end:?}"),
    );
    drop(h);
    drop(started);

    // First frame, cold then warm shader cache, each with a new core.
    let clip = match util::doctor_clip() {
        Ok(c) => c,
        Err(e) => {
            r.fail("test clip", e);
            return finish(&r, json_out);
        }
    };
    for pass in ["cold", "warm"] {
        first_frame(&mut r, &cfg, &clip, pass);
    }
    finish(&r, json_out)
}

fn first_frame(r: &mut Report, cfg: &EngineConfig, clip: &Path, pass: &str) {
    let started = match start_core(cfg, None) {
        Ok(s) => s,
        Err(e) => {
            r.fail(&format!("first frame ({pass})"), e.to_string());
            return;
        }
    };
    let h = started.handle.clone();
    let renderer = match OffscreenRenderer::start(&h, 1280, 720, Renderer::GpuNext) {
        Ok(x) => x,
        Err(e) => {
            r.fail(&format!("render context ({pass})"), e);
            return;
        }
    };
    let i = &renderer.info;
    r.ok(
        &format!("video device ({pass})"),
        format!(
            "{} FL{}{} in {:.1} ms; render context {} in {:.1} ms",
            i.adapter,
            i.feature_level,
            if i.warp { " (WARP)" } else { "" },
            i.device_ms,
            i.renderer,
            i.context_ms
        ),
    );
    let t0 = Instant::now();
    let _ = h.command_async(2, &["loadfile", &util::path_str(clip)]);
    let mut hw = String::new();
    let loaded = util::wait_for(
        &h,
        Duration::from_secs(10),
        |_| {},
        |ev| matches!(ev, Event::FileLoaded).then_some(()),
    );
    let load_ms = t0.elapsed().as_secs_f64() * 1000.0;
    let deadline = Instant::now() + Duration::from_secs(15);
    while renderer.first_frame_at().is_none() && Instant::now() < deadline {
        let _ = h.wait_event(0.01);
    }
    match (loaded, renderer.first_frame_at()) {
        (Some(()), Some(at)) => {
            std::thread::sleep(Duration::from_millis(400));
            if let Ok(v) = h.get_property_string("hwdec-current") {
                hw = v;
            }
            r.ok(
                &format!("first frame ({pass} shader cache)"),
                format!(
                    "file loaded {:.1} ms, first frame {:.1} ms after loadfile; hwdec-current={}",
                    load_ms,
                    (at - t0).as_secs_f64() * 1000.0,
                    if hw.is_empty() { "?" } else { &hw }
                ),
            );
        }
        other => r.fail(
            &format!("first frame ({pass} shader cache)"),
            format!("{other:?}"),
        ),
    }
    drop(renderer);
    drop(h);
    drop(started);
}

fn finish(r: &Report, json_out: Option<&Path>) -> i32 {
    println!("{} check(s) failed", r.failures);
    if let Some(path) = json_out {
        let body = serde_json::json!({ "failures": r.failures, "lines": r.lines });
        let _ = std::fs::write(path, serde_json::to_string_pretty(&body).unwrap_or_default());
    }
    if r.failures == 0 { 0 } else { 1 }
}
