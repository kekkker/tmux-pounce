//! `tmux-pounce load-config`: reads `@pounce-*` options, caches the config
//! and sets up key bindings. Run by the plugin script when tmux.conf loads.

use std::path::Path;
use std::process::ExitCode;

use crate::config::{Config, DISALLOWED_CHARS};
use crate::dirs;
use crate::tmux::Tmux;

/// Options the plugin sets itself, not user configuration.
const PRIVATE_OPTIONS: [&str; 2] = ["cli", SEEK_INPUT];

/// Holds the character typed at the seek prompt, so it reaches the shell
/// command quoted by tmux (`#{q:...}`) whatever it is.
const SEEK_INPUT: &str = "seek-input";

pub fn run() -> ExitCode {
    let tmux = Tmux::new("");
    let cli = std::env::current_exe().unwrap_or_else(|_| "tmux-pounce".into());

    let mut config = Config::default();
    let mut errors = Vec::new();
    for (name, value) in pounce_options(&tmux) {
        if let Err(message) = config.set(&name, &value) {
            errors.push(format!("@pounce-{name}: {message}"));
        }
    }
    if !errors.is_empty() {
        println!("[tmux-pounce] Configuration errors:");
        for error in errors {
            println!("  - {error}");
        }
        return ExitCode::FAILURE;
    }

    config.add_builtin_patterns();
    config.tmux_version = tmux
        .exec(&["-V"])
        .rsplit(' ')
        .next()
        .unwrap_or_default()
        .to_owned();
    if let Err(e) = config.save() {
        println!("[tmux-pounce] Could not save config: {e}");
        return ExitCode::FAILURE;
    }

    setup_bindings(&tmux, &config, &cli);
    ExitCode::SUCCESS
}

/// `(name, value)` of every `@pounce-*` option, name without the prefix.
fn pounce_options(tmux: &Tmux) -> Vec<(String, String)> {
    tmux.exec(&["show-options", "-g"])
        .lines()
        .filter_map(|line| line.split(' ').next()?.strip_prefix("@pounce-"))
        .filter(|name| !PRIVATE_OPTIONS.contains(name))
        .map(|name| {
            let value = tmux.exec(&["show-option", "-gv", &format!("@pounce-{name}")]);
            (name.to_owned(), value)
        })
        .collect()
}

fn setup_bindings(tmux: &Tmux, config: &Config, cli: &Path) {
    let cli_sh = shell_quote(&cli.to_string_lossy());

    if config.enable_bindings {
        let log = shell_quote(&dirs::log_path().to_string_lossy());
        for (key, mode) in [(&config.key, ""), (&config.jump_key, " --mode jump")] {
            let cmd = format!("{cli_sh} start{mode} '#{{pane_id}}' >>{log} 2>&1");
            tmux.exec(&["bind-key", key, "run-shell", "-b", &cmd]);
        }
    }

    // Opt-in, so bound even without the default bindings.
    if !config.seek_key.is_empty() {
        let log = shell_quote(&dirs::log_path().to_string_lossy());
        let prompt = format!(
            "set-option -g @pounce-{SEEK_INPUT} \"%%%\" ; \
             run-shell -b \"{cli_sh} start --seek #{{q:@pounce-{SEEK_INPUT}}} '#{{pane_id}}' >>{log} 2>&1\""
        );
        let copy_table = match tmux.exec(&["show-options", "-gwv", "mode-keys"]).as_str() {
            "vi" => "copy-mode-vi",
            _ => "copy-mode",
        };
        for table in ["prefix", copy_table] {
            let key = &config.seek_key;
            let args = [
                "bind-key",
                "-T",
                table,
                key,
                "command-prompt",
                "-1",
                "-p",
                "seek:",
                &prompt,
            ];
            tmux.exec(&args);
        }
    }

    // All pounce mode bindings in one tmux invocation. Without -b, tmux waits
    // for each send-input before handling the next key, so the letters of a
    // hint typed quickly can't arrive out of order.
    let mut args: Vec<String> = Vec::new();
    let mut bind = |key: String, command: &str| {
        if !args.is_empty() {
            args.push(";".into());
        }
        let cmd = format!("{cli_sh} send-input {command}");
        args.extend([
            "bind-key".into(),
            "-Tpounce".into(),
            key,
            "run-shell".into(),
            cmd,
        ]);
    };
    for c in ('a'..='z').filter(|c| !DISALLOWED_CHARS.contains(c)) {
        bind(c.to_string(), &format!("hint:{c}:main"));
        bind(
            c.to_ascii_uppercase().to_string(),
            &format!("hint:{c}:shift"),
        );
        bind(format!("C-{c}"), &format!("hint:{c}:ctrl"));
        bind(format!("M-{c}"), &format!("hint:{c}:alt"));
    }
    for (key, command) in [
        ("Space", "fzf"),
        ("C-c", "exit"),
        ("q", "exit"),
        ("Escape", "exit"),
        ("?", "toggle-help"),
        ("Enter", "noop"),
        ("Tab", "toggle-multi-mode"),
        ("Any", "noop"),
    ] {
        bind(key.to_owned(), command);
    }
    tmux.exec(&args);

    tmux.set_global_option("@pounce-cli", &cli.to_string_lossy());
}

fn shell_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', r"'\''"))
}

#[cfg(test)]
mod tests {
    #[test]
    fn shell_quotes() {
        assert_eq!(super::shell_quote("/a b/c"), "'/a b/c'");
        assert_eq!(super::shell_quote("it's"), r"'it'\''s'");
    }
}
