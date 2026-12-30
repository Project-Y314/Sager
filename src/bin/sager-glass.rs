//! Sager's native Liquid Glass window.
//!
//! ```text
//! cargo run --release --features glass --bin sager-glass
//! cargo run --release --features glass --bin sager-glass -- --capture DIR
//! cargo run --release --features glass --bin sager-glass -- --icon sager.ico
//! ```

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let mut capture: Option<String> = None;
    let mut icon: Option<String> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--capture" => capture = Some(args.next().unwrap_or_else(|| "captures".to_string())),
            "--icon" => match args.next() {
                Some(path) => icon = Some(path),
                None => {
                    eprintln!("--icon needs a file path");
                    std::process::exit(2);
                }
            },
            _ => {}
        }
    }

    if let Some(path) = icon {
        if let Err(e) = sager::glass::save_icon(&path) {
            eprintln!("icon failed: {e}");
            std::process::exit(1);
        }
        return;
    }

    if let Some(dir) = capture {
        if let Err(e) = sager::glass::capture(&dir) {
            eprintln!("capture failed: {e}");
            std::process::exit(1);
        }
        return;
    }

    sager::glass::run_app();
}
