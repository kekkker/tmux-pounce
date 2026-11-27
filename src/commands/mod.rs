pub mod load_config;
pub mod start;

use crate::dirs;
use crate::tmux::Tmux;

pub fn info() {
    let rows = [
        ("tmux-fingers", env!("CARGO_PKG_VERSION").to_owned()),
        ("xdg-root-folder", dirs::root().display().to_string()),
        ("log-path", dirs::log_path().display().to_string()),
        ("tmux-version", Tmux::new("").exec(&["-V"])),
        (
            "TERM",
            std::env::var("TERM").unwrap_or_else(|_| "not set".into()),
        ),
        (
            "SHELL",
            std::env::var("SHELL").unwrap_or_else(|_| "not set".into()),
        ),
    ];
    let width = rows.iter().map(|(name, _)| name.len()).max().unwrap_or(0);
    for (name, value) in rows {
        println!("{name:<width$}  {value}");
    }
}
