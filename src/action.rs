//! Runs the action bound to the modifier used to select a match.

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use crate::config::{COPY_ACTION, Config, OPEN_ACTION, PASTE_ACTION};
use crate::dirs;
use crate::tmux::{Pane, Tmux};

/// Actions given on the command line, overriding the configured ones.
#[derive(Debug, Default, Clone)]
pub struct Overrides {
    pub main: Option<String>,
    pub ctrl: Option<String>,
    pub alt: Option<String>,
    pub shift: Option<String>,
}

pub struct Selection<'a> {
    pub text: &'a str,
    pub hint: &'a str,
    pub modifier: &'a str,
    /// `(line, column)` of the match in the target pane.
    pub offset: Option<(usize, usize)>,
}

pub struct ActionRunner<'a> {
    pub config: &'a Config,
    pub tmux: &'a Tmux,
    pub overrides: &'a Overrides,
    /// Pane that was active when fingers started, where pastes go.
    pub original_pane: &'a Pane,
    /// Pane whose contents were hinted.
    pub target_pane: &'a Pane,
    pub jump: bool,
}

impl ActionRunner<'_> {
    pub fn run(&self, selection: &Selection) -> io::Result<()> {
        // Jumping only moves the cursor, the clipboard is left alone.
        if self.jump {
            if let Some(offset) = selection.offset {
                self.jump_to(offset);
            }
            return Ok(());
        }

        self.tmux
            .set_buffer(selection.text, self.config.use_system_clipboard)?;

        let action = self.action(selection.modifier);
        let argv = match action {
            COPY_ACTION => self.system_copy_command(),
            OPEN_ACTION => system_open_command(),
            PASTE_ACTION => Some(self.paste_command()),
            cmd => Some(
                shell_words::split(cmd)
                    .map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?,
            ),
        };
        let Some((program, args)) = argv.as_deref().and_then(<[String]>::split_first) else {
            return Ok(());
        };

        let stderr = OpenOptions::new()
            .create(true)
            .append(true)
            .open(dirs::root().join("action-stderr"))?;
        let mut command = Command::new(program);
        command
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .stderr(stderr)
            .env("MODIFIER", selection.modifier)
            .env("HINT", selection.hint);
        if !self.original_pane.pane_current_path.is_empty() {
            command.current_dir(&self.original_pane.pane_current_path);
        }

        let mut child = command.spawn()?;
        let input = if action == OPEN_ACTION {
            expand_home(selection.text, &dirs::home())
        } else {
            selection.text.to_owned()
        };
        // Dropping stdin closes it, so the action sees EOF. It keeps running
        // on its own after fingers exits.
        child
            .stdin
            .take()
            .expect("stdin is piped")
            .write_all(input.as_bytes())
    }

    fn action(&self, modifier: &str) -> &str {
        let (overridden, configured) = match modifier {
            "main" => (&self.overrides.main, &self.config.main_action),
            "shift" => (&self.overrides.shift, &self.config.shift_action),
            "alt" => (&self.overrides.alt, &self.config.alt_action),
            "ctrl" => (&self.overrides.ctrl, &self.config.ctrl_action),
            _ => return "",
        };
        overridden.as_deref().unwrap_or(configured)
    }

    fn jump_to(&self, (line, column): (usize, usize)) {
        let pane = self.target_pane.pane_id.as_str();
        self.tmux.exec(&["copy-mode", "-t", pane]);
        self.tmux.exec(&["send-keys", "-t", pane, "-X", "top-line"]);
        if line > 0 {
            self.tmux.exec(&[
                "send-keys",
                "-t",
                pane,
                "-N",
                &line.to_string(),
                "-X",
                "cursor-down",
            ]);
        }
        if column > 0 {
            self.tmux.exec(&[
                "send-keys",
                "-t",
                pane,
                "-N",
                &column.to_string(),
                "-X",
                "cursor-right",
            ]);
        }
    }

    fn paste_command(&self) -> Vec<String> {
        let pane = &self.original_pane.pane_id;
        let mut argv = vec!["tmux".to_owned()];
        if self.original_pane.pane_in_mode {
            argv.extend(["send-keys", "-t", pane, "-X", "cancel", ";"].map(String::from));
        }
        argv.extend(["paste-buffer", "-t", pane].map(String::from));
        argv
    }

    fn system_copy_command(&self) -> Option<Vec<String>> {
        if !self.config.use_system_clipboard {
            return None;
        }
        let command = if program_exists("pbcopy") {
            if program_exists("reattach-to-user-namespace") {
                "reattach-to-user-namespace"
            } else {
                "pbcopy"
            }
        } else if program_exists("clip.exe") {
            "clip.exe"
        } else if program_exists("wl-copy") {
            "wl-copy"
        } else if program_exists("xclip") {
            "xclip -selection clipboard"
        } else if program_exists("xsel") {
            "xsel -i --clipboard"
        } else if program_exists("putclip") {
            "putclip"
        } else {
            return None;
        };
        Some(command.split(' ').map(String::from).collect())
    }
}

fn system_open_command() -> Option<Vec<String>> {
    ["cygstart", "xdg-open", "open"]
        .into_iter()
        .find(|program| program_exists(program))
        .map(|program| vec!["xargs".to_owned(), program.to_owned()])
}

fn program_exists(program: &str) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::env::var_os("PATH").is_some_and(|path| {
        std::env::split_paths(&path).any(|dir| {
            dir.join(program)
                .metadata()
                .is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        })
    })
}

/// Expands a leading `~` so openers get a usable path.
fn expand_home(text: &str, home: &Path) -> String {
    match text.strip_prefix('~') {
        Some(rest) if rest.is_empty() || rest.starts_with('/') => {
            format!("{}{rest}", home.display())
        }
        _ => text.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_home() {
        let home = Path::new("/home/me");
        assert_eq!(expand_home("~/notes.md", home), "/home/me/notes.md");
        assert_eq!(expand_home("~", home), "/home/me");
        assert_eq!(expand_home("~bob/x", home), "~bob/x");
        assert_eq!(expand_home("/etc/hosts", home), "/etc/hosts");
    }

    #[test]
    fn finds_programs_on_path() {
        assert!(program_exists("sh"));
        assert!(!program_exists("definitely-not-a-real-program-xyz"));
    }
}
