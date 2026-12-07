//! MediaForm: a fast, light media player for Windows.
#![windows_subsystem = "windows"]
// ponytail: the spike's window code is being replaced by the interface (M2); parts it does not use yet are
// kept until then. Remove this allow when M2.2 lands.
#![allow(dead_code)]

mod app;
mod dev;
mod engine;
mod gfx;
mod msg;
mod video;
mod win;

fn main() {
    let files: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.to_string_lossy().into_owned())
        .filter(|a| !a.starts_with("--"))
        .map(|a| {
            std::path::absolute(&a)
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or(a)
        })
        .collect();
    std::process::exit(app::run(app::Args { files }));
}
