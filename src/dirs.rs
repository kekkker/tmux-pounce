//! Filesystem locations, following the XDG base directory spec.
//!
//! State is kept per tmux server (keyed by the server pid from `$TMUX`), so
//! several servers with different configs don't clash.

use std::env;
use std::io;
use std::path::PathBuf;

/// `$XDG_STATE_HOME/tmux-fingers`
pub fn app_state() -> PathBuf {
    let base = env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .unwrap_or_else(|| home().join(".local/state"));
    base.join("tmux-fingers")
}

pub fn home() -> PathBuf {
    env::var_os("HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/"))
}

fn tmux_pid() -> String {
    env::var("TMUX")
        .ok()
        .and_then(|tmux| tmux.split(',').nth(1).map(str::to_owned))
        .unwrap_or_else(|| "0000".to_owned())
}

pub fn root() -> PathBuf {
    app_state().join(format!("tmux-{}", tmux_pid()))
}

pub fn log_path() -> PathBuf {
    app_state().join("fingers.log")
}

pub fn config_path() -> PathBuf {
    root().join("config.json")
}

pub fn socket_path() -> PathBuf {
    root().join("fingers.sock")
}

pub fn ensure() -> io::Result<()> {
    std::fs::create_dir_all(root())
}
