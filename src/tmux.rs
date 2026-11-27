//! Thin wrapper over the `tmux` command line client.

use std::io::{self, Write};
use std::process::{Command, Stdio};

/// Separates fields in format output. Free-form fields go last.
const SEP: char = '\x1f';

const PANE_FORMAT: &str = "#{pane_id}\x1f#{window_id}\x1f#{pane_width}\x1f#{pane_height}\x1f\
#{pane_in_mode}\x1f#{scroll_position}\x1f#{window_zoomed_flag}\x1f#{pane_current_path}";

const WINDOW_FORMAT: &str = "#{window_id}\x1f#{pane_id}\x1f#{pane_tty}";

#[derive(Debug, Clone, PartialEq)]
pub struct Pane {
    pub pane_id: String,
    pub window_id: String,
    pub pane_width: usize,
    pub pane_height: usize,
    pub pane_in_mode: bool,
    pub scroll_position: Option<usize>,
    pub window_zoomed_flag: bool,
    pub pane_current_path: String,
}

impl Pane {
    fn parse(line: &str) -> Option<Pane> {
        let mut f = line.splitn(8, SEP);
        Some(Pane {
            pane_id: f.next()?.to_owned(),
            window_id: f.next()?.to_owned(),
            pane_width: f.next()?.parse().ok()?,
            pane_height: f.next()?.parse().ok()?,
            pane_in_mode: f.next()? == "1",
            scroll_position: f.next()?.parse().ok(),
            window_zoomed_flag: f.next()? == "1",
            pane_current_path: f.next()?.to_owned(),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Window {
    pub window_id: String,
    pub pane_id: String,
    pub pane_tty: String,
}

/// tmux version as `(major, minor, patch)`, where the patch is the letter
/// suffix: `3.3a` is `(3, 3, 1)`.
pub type Version = (u32, u32, u32);

pub fn parse_version(version: &str) -> Option<Version> {
    let start = version.find(|c: char| c.is_ascii_digit())?;
    let rest = &version[start..];
    let (major, rest) = rest.split_once('.')?;
    let minor_len = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    let minor = rest[..minor_len].parse().ok()?;
    let patch = rest[minor_len..]
        .chars()
        .next()
        .filter(char::is_ascii_lowercase)
        .map_or(0, |c| c as u32 - 'a' as u32 + 1);
    Some((major.parse().ok()?, minor, patch))
}

pub struct Tmux {
    version: Version,
}

impl Tmux {
    /// Unparseable versions (`master`, `next-3.6`) are treated as the newest.
    pub fn new(version: &str) -> Tmux {
        Tmux {
            version: parse_version(version).unwrap_or((u32::MAX, 0, 0)),
        }
    }

    /// Runs a tmux command and returns its stdout with the trailing newline
    /// removed. Errors are reported by tmux on stderr, which is discarded.
    pub fn exec<S: AsRef<std::ffi::OsStr>>(&self, args: &[S]) -> String {
        let output = Command::new("tmux")
            .args(args)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output();
        match output {
            Ok(output) => {
                let mut out = String::from_utf8_lossy(&output.stdout).into_owned();
                if out.ends_with('\n') {
                    out.pop();
                }
                out
            }
            Err(_) => String::new(),
        }
    }

    pub fn find_pane_by_id(&self, id: &str) -> Option<Pane> {
        Pane::parse(&self.exec(&["display-message", "-t", id, "-p", PANE_FORMAT]))
    }

    pub fn list_panes(&self, filter: &str, target: &str) -> Vec<Pane> {
        self.exec(&["list-panes", "-F", PANE_FORMAT, "-t", target, "-f", filter])
            .lines()
            .filter_map(Pane::parse)
            .collect()
    }

    pub fn capture_pane(&self, pane: &Pane, join: bool) -> String {
        let mut args = vec![
            "capture-pane".to_owned(),
            "-p".into(),
            "-t".into(),
            pane.pane_id.clone(),
        ];
        if join {
            args.push("-J".into());
        }
        if let (true, Some(scroll)) = (pane.pane_in_mode, pane.scroll_position) {
            let start = -(scroll as i64);
            let end = pane.pane_height as i64 - scroll as i64 - 1;
            args.extend(["-S".into(), start.to_string(), "-E".into(), end.to_string()]);
        }
        self.exec(&args)
    }

    pub fn create_window(&self, name: &str, cmd: &str) -> Option<Window> {
        let out = self.exec(&[
            "new-window",
            "-c",
            "#{pane_current_path}",
            "-P",
            "-d",
            "-n",
            name,
            "-F",
            WINDOW_FORMAT,
            cmd,
        ]);
        let mut f = out.splitn(3, SEP);
        Some(Window {
            window_id: f.next()?.to_owned(),
            pane_id: f.next()?.to_owned(),
            pane_tty: f.next()?.to_owned(),
        })
    }

    fn zoom_flag(&self) -> Option<&'static str> {
        (self.version >= (3, 1, 0)).then_some("-Z")
    }

    pub fn swap_panes(&self, src: &str, dst: &str) {
        let mut args = vec!["swap-pane", "-d", "-s", src, "-t", dst];
        args.extend(self.zoom_flag());
        self.exec(&args);
    }

    pub fn select_pane(&self, id: &str) {
        let mut args = vec!["select-pane", "-t", id];
        args.extend(self.zoom_flag());
        self.exec(&args);
    }

    pub fn kill_pane(&self, id: &str) {
        self.exec(&["kill-pane", "-t", id]);
    }

    pub fn resize_window(&self, window_id: &str, width: usize, height: usize) {
        self.exec(&[
            "resize-window",
            "-t",
            window_id,
            "-x",
            &width.to_string(),
            "-y",
            &height.to_string(),
        ]);
    }

    pub fn set_key_table(&self, table: &str) {
        self.exec(&["set-window-option", "key-table", table]);
        self.exec(&["switch-client", "-T", table]);
    }

    pub fn set_global_option(&self, name: &str, value: &str) {
        self.exec(&["set-option", "-g", name, value]);
    }

    pub fn disable_prefix(&self) {
        self.set_global_option("prefix", "None");
        self.set_global_option("prefix2", "None");
    }

    pub fn display_message(&self, msg: &str, delay_ms: u32) {
        self.exec(&["display-message", "-d", &delay_ms.to_string(), msg]);
    }

    /// Loads `value` into a tmux buffer, and into the system clipboard via
    /// tmux (OSC 52) when asked and supported.
    pub fn set_buffer(&self, value: &str, use_system_clipboard: bool) -> io::Result<()> {
        let mut args = vec!["load-buffer"];
        if use_system_clipboard && self.version >= (3, 2, 0) {
            args.push("-w");
        }
        args.push("-");
        let mut child = Command::new("tmux")
            .args(&args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        child
            .stdin
            .take()
            .expect("stdin is piped")
            .write_all(value.as_bytes())?;
        child.wait()?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_versions() {
        assert_eq!(parse_version("3.1"), Some((3, 1, 0)));
        assert_eq!(parse_version("3.1b"), Some((3, 1, 2)));
        assert_eq!(parse_version("3.3a"), Some((3, 3, 1)));
        assert_eq!(parse_version("next-3.6"), Some((3, 6, 0)));
        assert_eq!(parse_version("master"), None);
        assert!(parse_version("3.0a").unwrap() < parse_version("3.1").unwrap());
        assert!(parse_version("3.10").unwrap() > parse_version("3.9a").unwrap());
    }

    #[test]
    fn parses_panes_with_any_path() {
        let line = "%3\x1f@1\x1f80\x1f24\x1f1\x1f5\x1f0\x1f/tmp/we;ird\x1fpath";
        let pane = Pane::parse(line).unwrap();
        assert_eq!(pane.pane_id, "%3");
        assert_eq!((pane.pane_width, pane.pane_height), (80, 24));
        assert!(pane.pane_in_mode && !pane.window_zoomed_flag);
        assert_eq!(pane.scroll_position, Some(5));
        assert_eq!(pane.pane_current_path, "/tmp/we;ird\x1fpath");

        let not_scrolled = "%3\x1f@1\x1f80\x1f24\x1f0\x1f\x1f1\x1f/";
        assert_eq!(Pane::parse(not_scrolled).unwrap().scroll_position, None);
    }
}
