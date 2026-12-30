//! Sager's single Windows executable.
//!
//! Normal launch: tray engine + glass popup.
//! `--background`: tray engine only (used by Windows startup).
//! `--capture DIR` / `--icon FILE`: development utilities.

#![windows_subsystem = "windows"]

fn main() {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        #[cfg(feature = "glass")]
        match arg.as_str() {
            "--capture" => {
                let dir = args.next().unwrap_or_else(|| "captures".to_string());
                if let Err(e) = sager::glass::capture(&dir) {
                    eprintln!("capture failed: {e}");
                    std::process::exit(1);
                }
                return;
            }
            "--icon" => {
                let Some(path) = args.next() else {
                    eprintln!("--icon needs a file path");
                    std::process::exit(2);
                };
                if let Err(e) = sager::glass::save_icon(&path) {
                    eprintln!("icon failed: {e}");
                    std::process::exit(1);
                }
                return;
            }
            _ => {}
        }
        #[cfg(not(feature = "glass"))]
        let _ = arg;
    }

    sager::run();
}
