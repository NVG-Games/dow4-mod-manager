// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use dow4mm::ui::{self, StartOptions};
use std::path::PathBuf;

/// `--game <folder>`, `--lang ru|en`, and for development `--tab <name>` and `--screenshot <file.png>`.
fn parse_args() -> StartOptions {
    let mut opts = StartOptions::default();
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--game" => opts.game = args.next().map(PathBuf::from),
            "--screenshot" => opts.screenshot = args.next().map(PathBuf::from),
            "--tab" => opts.tab = args.next(),
            "--lang" => opts.lang = args.next(),
            _ => {}
        }
    }
    opts
}

fn main() {
    if let Err(e) = ui::run(parse_args()) {
        eprintln!("dow4mm: {e}");
        std::process::exit(1);
    }
}
