//! MediaForm: a fast, light media player for Windows.
#![windows_subsystem = "windows"]

mod app;
mod dev;
mod engine;
mod frame;
mod gfx;
mod msg;
mod platform;
mod ui;
mod video;
mod views;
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
    std::process::exit(app::run(app::Args { files, append: false }));
}
