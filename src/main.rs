// No console window in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use dow4mm::cli;
use dow4mm::ui::{self, StartOptions};
use std::path::PathBuf;

/// `--game <folder>`, `--lang ru|en`, and for development `--tab <name>` and `--screenshot <file.png>`.
fn parse_args(args: &[String]) -> StartOptions {
    let mut opts = StartOptions::default();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--game" => opts.game = it.next().map(PathBuf::from),
            "--screenshot" => opts.screenshot = it.next().map(PathBuf::from),
            "--tab" => opts.tab = it.next().cloned(),
            "--lang" => opts.lang = it.next().cloned(),
            _ => {}
        }
    }
    opts
}

/// A GUI-subsystem exe has no console; borrow the one of the terminal that started it, if any.
#[cfg(windows)]
fn attach_parent_console() {
    #[link(name = "kernel32")]
    extern "system" {
        fn AttachConsole(process_id: u32) -> i32;
    }
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    unsafe {
        AttachConsole(ATTACH_PARENT_PROCESS);
    }
}

#[cfg(not(windows))]
fn attach_parent_console() {}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let opts = parse_args(&args);
    match cli::parse(&args) {
        Err(e) => {
            attach_parent_console();
            eprintln!("dow4mm: {e}");
            std::process::exit(1);
        }
        Ok(commands) if !commands.is_empty() => {
            attach_parent_console();
            std::process::exit(cli::run(opts.game, &commands));
        }
        Ok(_) => {}
    }
    if let Err(e) = ui::run(opts) {
        eprintln!("dow4mm: {e}");
        std::process::exit(1);
    }
}
